<script lang="ts">
  import { tick } from 'svelte';
  import { latestRequest } from '../campaigns/view';
  import { catalogError } from '../catalog/api';
  import { kindLabel } from '../catalog/homebrew/fields/schema';
  import { abilityLabels, skillLabels } from './labels';
  import type { CatalogOption, EntryRef } from './api';
  import { hitDiceTypes } from './transcription';
  import type { Transcription, TranscribedProficiencyRank } from './transcription';

  let {
    value = $bindable(),
    references = [],
    disabled = false,
    searchReferences,
  }: {
    value: Transcription;
    references?: readonly CatalogOption[];
    disabled?: boolean;
    searchReferences?: (query: string, kind: string, signal: AbortSignal) => Promise<readonly CatalogOption[]>;
  } = $props();

  const uid = $props.id();
  const denominations = [
    ['cp', 'Rame'],
    ['sp', 'Argento'],
    ['ep', 'Electrum'],
    ['gp', 'Oro'],
    ['pp', 'Platino'],
  ] as const;
  const abilities = [
    ['strength', abilityLabels.str],
    ['dexterity', abilityLabels.dex],
    ['constitution', abilityLabels.con],
    ['intelligence', abilityLabels.int],
    ['wisdom', abilityLabels.wis],
    ['charisma', abilityLabels.cha],
  ] as const;
  const rankLabels = {
    none: 'Senza competenza', half: 'Mezza competenza', proficient: 'Competenza', expertise: 'Maestria',
  } satisfies Record<TranscribedProficiencyRank, string>;
  const skillRanks = ['none', 'half', 'proficient', 'expertise'] as const;
  const savingThrowRanks = ['none', 'proficient'] as const;
  const itemKinds: readonly string[] = ['item', 'equipment', 'weapon', 'armor', 'shield', 'magic-item'];
  const maximumCount = 4_294_967_295;
  const hitPointFields = [
    ['maximum', 'Massimi', 1],
    ['current', 'Attuali', 0],
    ['temporary', 'Temporanei', 0],
  ] as const;
  const searchRequests = latestRequest();

  type RowGroup = 'resources' | 'items' | 'effects' | 'corrections';
  type Picker = { id: string; itemsOnly: boolean };
  type Resource = Transcription['resources'][number];

  let picker = $state<Picker>();
  let query = $state('');
  let kind = $state('');
  let retry = $state(0);
  let searching = $state(false);
  let searchError = $state('');
  let results = $state<readonly CatalogOption[]>([]);
  let selectedLabels = $state<Record<string, string>>({});
  let providedReferences = $derived(new Map(references.map(option => [referenceKey(option.reference), option])));

  let matches = $derived.by(() => {
    if (!picker) return [];
    const words = searchable(query).split(/\s+/).filter(Boolean);
    const candidates = searchReferences ? results : references;
    const seen = new Set<string>();
    const attached = new Set(value.references.map(referenceKey));
    return candidates.filter(option => {
      if (picker?.itemsOnly && !itemKinds.includes(option.kind)) return false;
      if (kind && option.kind !== kind) return false;
      const key = referenceKey(option.reference);
      if (seen.has(key) || (picker?.id === 'references' && attached.has(key))) return false;
      seen.add(key);
      if (searchReferences) return true;
      const haystack = searchable(`${option.name} ${option.sourceName} ${option.source} ${option.reference.entryId}`);
      return words.every(word => haystack.includes(word));
    });
  });
  const resultLimit = 20;

  function searchable(text: string) {
    return text.normalize('NFD').replace(/\p{M}/gu, '').trim().toLocaleLowerCase('it');
  }

  function referenceKey(reference: EntryRef) {
    return [reference.packId, reference.packVersion, reference.entryId, reference.revision].join(':');
  }

  function optionLabel(option: CatalogOption) {
    return `${option.name} · ${option.sourceName} · ${option.reference.packVersion}`;
  }

  function referenceLabel(reference: EntryRef) {
    const key = referenceKey(reference);
    const option = providedReferences.get(key);
    return option ? optionLabel(option) : selectedLabels[key] ?? `${reference.entryId} · ${reference.packVersion}`;
  }

  function focusField(id: string) {
    void tick().then(() => document.getElementById(`${uid}-${id}`)?.focus());
  }

  function togglePicker(id: string, itemsOnly: boolean) {
    if (picker?.id === id) {
      picker = undefined;
      focusField(`picker-${id}`);
      return;
    }
    query = '';
    kind = '';
    picker = { id, itemsOnly };
    focusField(`query-${id}`);
  }

  function selectReference(id: string, option: CatalogOption, onSelect: (option: CatalogOption) => void) {
    selectedLabels[referenceKey(option.reference)] = optionLabel(option);
    onSelect(option);
    picker = undefined;
    focusField(`picker-${id}`);
  }

  function addAbilityScores() {
    value = {
      ...value,
      abilityScores: { strength: 10, dexterity: 10, constitution: 10, intelligence: 10, wisdom: 10, charisma: 10 },
    };
    focusField('ability-strength');
  }

  function removeAbilityScores() {
    value = { ...value, abilityScores: undefined };
    focusField('add-abilities');
  }

  function changeProficiency(key: string, rank: TranscribedProficiencyRank | '') {
    const proficiencyRanks = { ...value.proficiencyRanks };
    if (rank) proficiencyRanks[key] = rank;
    else delete proficiencyRanks[key];
    value = { ...value, proficiencyRanks: Object.keys(proficiencyRanks).length ? proficiencyRanks : undefined };
  }

  function addResource() {
    const id = crypto.randomUUID();
    value = { ...value, resources: [...value.resources, { id, kind: 'custom', name: '', current: 0, maximum: 0 }] };
    focusField(`row-resources-${id}`);
  }

  function changeResourceKind(resource: Resource, next: Resource['kind']) {
    value = { ...value, resources: replaceRow(value.resources, resource.id, {
      kind: next,
      name: next === 'custom' ? '' : undefined,
      slotLevel: next === 'spellSlot' || next === 'pactSlot' ? resource.slotLevel ?? 1 : undefined,
      die: next === 'hitDie' ? resource.die ?? hitDiceTypes.find(die =>
        !value.resources.some(other => other.id !== resource.id && other.kind === 'hitDie' && other.die === die)) : undefined,
    }) };
  }

  function addItem() {
    const id = crypto.randomUUID();
    value = { ...value, items: [...value.items, { id, name: '', description: '', quantity: 1 }] };
    focusField(`row-items-${id}`);
  }

  function addEffect() {
    const id = crypto.randomUUID();
    value = { ...value, effects: [...value.effects, { id, name: '', description: '' }] };
    focusField(`row-effects-${id}`);
  }

  function addCorrection() {
    const id = crypto.randomUUID();
    value = { ...value, corrections: [...value.corrections, { id, label: '', value: '' }] };
    focusField(`row-corrections-${id}`);
  }

  function removeRow(group: RowGroup, id: string) {
    if (picker?.id === `${group}-${id}`) picker = undefined;
    const rows = value[group];
    const index = rows.findIndex(row => row.id === id);
    if (index < 0) return;
    value = { ...value, [group]: rows.filter(row => row.id !== id) };
    const next = rows[index + 1] ?? rows[index - 1];
    focusField(next ? `row-${group}-${next.id}` : `add-${group}`);
  }

  function replaceRow<Row extends { id: string }>(rows: Row[], id: string, patch: Partial<Row>) {
    return rows.map(row => row.id === id ? { ...row, ...patch } : row);
  }

  function unlinkReference(id: string, unlink: () => void) {
    unlink();
    focusField(`picker-${id}`);
  }

  $effect(() => {
    const search = searchReferences;
    const term = query.trim();
    const category = kind;
    void retry;
    results = [];
    searchError = '';
    searching = false;
    if (!picker || !search || !term || disabled) return;

    const request = searchRequests.begin();
    searching = true;
    const timer = setTimeout(async () => {
      try {
        const response = await search(term, category, request.signal);
        if (request.current()) results = response;
      } catch (error) {
        if (request.current()) searchError = catalogError(error, 'Impossibile cercare nel Compendium.');
      } finally {
        if (request.current()) searching = false;
      }
    }, 250);

    return () => {
      clearTimeout(timer);
      searchRequests.cancel();
    };
  });
</script>

{#snippet referencePicker(id: string, label: string, itemsOnly: boolean, onSelect: (option: CatalogOption) => void)}
  <button id={`${uid}-picker-${id}`} class="shell-button" type="button" aria-expanded={picker?.id === id}
    aria-controls={picker?.id === id ? `${uid}-results-${id}` : undefined}
    onclick={() => togglePicker(id, itemsOnly)}>{label}</button>
  {#if picker?.id === id}
    <div id={`${uid}-results-${id}`} class="reference-picker">
      <div class="field-grid">
        <label class="shell-field">
          Nome o manuale
          <input id={`${uid}-query-${id}`} type="search" bind:value={query} autocomplete="off" data-op-ignore
            onkeydown={(event) => {
              if (event.key === 'Enter') event.preventDefault();
              if (event.key === 'Escape') togglePicker(id, itemsOnly);
            }} />
        </label>
        {#if itemsOnly}
          <label class="shell-field">
            Categoria
            <select bind:value={kind}>
              <option value="">Tutti gli oggetti</option>
              {#each itemKinds as category (category)}
                <option value={category}>{kindLabel(category)}</option>
              {/each}
            </select>
          </label>
        {/if}
      </div>
      {#if searching}
        <p class="shell-hint" role="status">Ricerca nel Compendium…</p>
      {:else if searchError}
        <p class="shell-alert" role="alert">{searchError}</p>
        <button type="button" class="shell-button" onclick={() => { retry += 1; }}>Riprova</button>
      {:else if searchReferences && !query.trim()}
        <p class="shell-hint">Inserisci un nome o un manuale.</p>
      {:else if matches.length}
        <ul class="reference-results" aria-label="Risultati nel Compendium">
          {#each matches.slice(0, resultLimit) as option (referenceKey(option.reference))}
            <li>
              <button type="button" class="shell-button" onclick={() => selectReference(id, option, onSelect)}>
                {optionLabel(option)}
              </button>
            </li>
          {/each}
        </ul>
        {#if matches.length > resultLimit}
          <p class="shell-hint" role="status">Affina la ricerca per trovare altre voci.</p>
        {/if}
      {:else}
        <p class="shell-hint" role="status">Nessuna voce corrispondente disponibile.</p>
      {/if}
    </div>
  {/if}
{/snippet}

{#snippet attachedReference(id: string, reference: EntryRef | undefined, itemsOnly: boolean, onSelect: (option: CatalogOption) => void, unlink: () => void)}
  <div class="reference-field">
    {#if reference}
      <div class="reference-row">
        <span>{referenceLabel(reference)}</span>
        <button type="button" class="shell-button" aria-label={`Scollega ${referenceLabel(reference)}`}
          onclick={() => unlinkReference(id, unlink)}>Scollega</button>
      </div>
    {/if}
    {@render referencePicker(id, reference ? 'Cambia voce del Compendium' : 'Collega una voce del Compendium', itemsOnly, onSelect)}
  </div>
{/snippet}

<fieldset class="transcription" {disabled}>
  <fieldset class="transcription-section">
    <legend>Livello e punti ferita</legend>
    <div class="field-grid">
      <label class="shell-field">
        Livello raggiunto
        <input type="number" min="1" max="20" required
          bind:value={() => value.level, level => value = { ...value, level }} />
      </label>
      {#each hitPointFields as [field, label, min] (field)}
        <label class="shell-field">
          PF {label.toLocaleLowerCase('it')}
          <input type="number" {min} max={field === 'current' ? value.hitPoints.maximum : maximumCount}
            required bind:value={() => value.hitPoints[field],
              count => value = { ...value, hitPoints: { ...value.hitPoints, [field]: count } }} />
        </label>
      {/each}
    </div>
  </fieldset>

  <fieldset class="transcription-section">
    <legend>Punteggi di caratteristica</legend>
    {#if value.abilityScores}
      <div class="field-grid">
        {#each abilities as [ability, label] (ability)}
          <label class="shell-field">
            {label}
            <input id={`${uid}-ability-${ability}`} type="number" min="1" max="30" required
              bind:value={() => value.abilityScores?.[ability], (score) => {
                if (value.abilityScores) {
                  value = { ...value, abilityScores: { ...value.abilityScores, [ability]: score } };
                }
              }} />
          </label>
        {/each}
      </div>
      <button type="button" class="shell-button" onclick={removeAbilityScores}>Rimuovi i punteggi di caratteristica</button>
    {:else}
      <button id={`${uid}-add-abilities`} type="button" class="shell-button" onclick={addAbilityScores}>
        Registra i punteggi di caratteristica
      </button>
    {/if}
  </fieldset>

  <details class="transcription-section">
    <summary>Competenze in abilità e tiri salvezza</summary>
    <p>Lascia «Non registrata» per le competenze che non puoi verificare sulla scheda.</p>
    <fieldset class="proficiency-fields">
      <legend>Tiri salvezza</legend>
      <div class="field-grid">
        {#each Object.entries(abilityLabels) as [ability, label] (ability)}
          {@render proficiencyField(`saving-throw.${ability}`, label, savingThrowRanks)}
        {/each}
      </div>
    </fieldset>
    <fieldset class="proficiency-fields">
      <legend>Abilità</legend>
      <div class="field-grid">
        {#each skillLabels as [skill, , label] (skill)}
          {@render proficiencyField(`skill.${skill}`, label, skillRanks)}
        {/each}
      </div>
    </fieldset>
  </details>

  <fieldset class="transcription-section">
    <legend>Risorse</legend>
    {#each value.resources as resource, index (resource.id)}
      <div class="transcription-row">
        <div class="field-grid">
          <label class="shell-field">
            Tipo di risorsa
            <select id={`${uid}-row-resources-${resource.id}`} value={resource.kind}
              onchange={(event) => changeResourceKind(resource, event.currentTarget.value as Resource['kind'])}>
              <option value="custom">Risorsa personalizzata</option>
              <option value="spellSlot">Slot incantesimo</option>
              <option value="pactSlot">Slot di Magia del Patto</option>
              <option value="hitDie">Dadi vita</option>
            </select>
          </label>
          {#if resource.kind === 'custom'}
            <label class="shell-field">
              Nome
              <input type="text" autocomplete="off" data-op-ignore required bind:value={() => resource.name,
                name => value = { ...value, resources: replaceRow(value.resources, resource.id, { name }) }} />
            </label>
          {:else if resource.kind === 'hitDie'}
            <label class="shell-field">
              Tipo di dado vita
              <select required bind:value={() => resource.die,
                die => value = { ...value, resources: replaceRow(value.resources, resource.id, { die }) }}>
                <option value={undefined} disabled>Scegli un dado</option>
                {#each hitDiceTypes as die}
                  <option value={die} disabled={value.resources.some(other =>
                    other.id !== resource.id && other.kind === 'hitDie' && other.die === die)}>{die}</option>
                {/each}
              </select>
            </label>
          {:else}
            <label class="shell-field">
              Livello dello slot
              <input type="number" min="1" max="9" required bind:value={() => resource.slotLevel,
                slotLevel => value = { ...value, resources: replaceRow(value.resources, resource.id, { slotLevel }) }} />
            </label>
          {/if}
          <label class="shell-field">
            Massimo
            <input type="number" min={resource.kind === 'hitDie' ? 1 : 0} max={resource.kind === 'hitDie' ? value.level : maximumCount} required bind:value={() => resource.maximum,
              maximum => value = { ...value, resources: replaceRow(value.resources, resource.id, { maximum }) }} />
          </label>
          <label class="shell-field">
            Attuale
            <input type="number" min="0" max={resource.maximum} required bind:value={() => resource.current,
              current => value = { ...value, resources: replaceRow(value.resources, resource.id, { current }) }} />
          </label>
        </div>
        <button class="shell-button" type="button" aria-label={`Rimuovi risorsa ${resource.name || index + 1}`}
          onclick={() => removeRow('resources', resource.id)}>Rimuovi risorsa</button>
      </div>
    {/each}
    <button id={`${uid}-add-resources`} class="shell-button" type="button" onclick={addResource}>Aggiungi risorsa</button>
  </fieldset>

  <fieldset class="transcription-section">
    <legend>Monete</legend>
    <div class="field-grid">
      {#each denominations as [denomination, label] (denomination)}
        <label class="shell-field">
          {label}
          <input type="number" min="0" max={maximumCount} required bind:value={() => value.coins[denomination],
            count => value = { ...value, coins: { ...value.coins, [denomination]: count } }} />
        </label>
      {/each}
    </div>
  </fieldset>

  <fieldset class="transcription-section">
    <legend>Oggetti posseduti</legend>
    {#each value.items as item, index (item.id)}
      <div class="transcription-row">
        <div class="field-grid">
          <label class="shell-field">
            {item.reference ? 'Nome personale (facoltativo)' : 'Nome'}
            <input id={`${uid}-row-items-${item.id}`} type="text" autocomplete="off" data-op-ignore required={!item.reference} bind:value={() => item.name,
              name => value = { ...value, items: replaceRow(value.items, item.id, { name }) }} />
          </label>
          <label class="shell-field">
            Quantità
            <input type="number" min="1" max={maximumCount} required bind:value={() => item.quantity,
              quantity => value = { ...value, items: replaceRow(value.items, item.id, { quantity }) }} />
          </label>
        </div>
        <label class="shell-field">
          Descrizione
          <textarea rows="3" data-op-ignore required={!item.reference} bind:value={() => item.description,
            description => value = { ...value, items: replaceRow(value.items, item.id, { description }) }}></textarea>
        </label>
        {@render attachedReference(`items-${item.id}`, item.reference, true,
          option => value = { ...value, items: replaceRow(value.items, item.id, {
            reference: option.reference,
          }) },
          () => value = { ...value, items: replaceRow(value.items, item.id, { reference: undefined }) })}
        <button class="shell-button" type="button" aria-label={`Rimuovi oggetto ${item.name || index + 1}`}
          onclick={() => removeRow('items', item.id)}>Rimuovi oggetto</button>
      </div>
    {/each}
    <button id={`${uid}-add-items`} class="shell-button" type="button" onclick={addItem}>Aggiungi oggetto</button>
  </fieldset>

  <fieldset class="transcription-section">
    <legend>Effetti attivi</legend>
    {#each value.effects as effect, index (effect.id)}
      <div class="transcription-row">
        <label class="shell-field">
          {effect.reference ? 'Nome personale (facoltativo)' : 'Nome'}
          <input id={`${uid}-row-effects-${effect.id}`} type="text" autocomplete="off" data-op-ignore required={!effect.reference} bind:value={() => effect.name,
            name => value = { ...value, effects: replaceRow(value.effects, effect.id, { name }) }} />
        </label>
        <label class="shell-field">
          Descrizione
          <textarea rows="3" data-op-ignore bind:value={() => effect.description,
            description => value = { ...value, effects: replaceRow(value.effects, effect.id, { description }) }}></textarea>
        </label>
        {@render attachedReference(`effects-${effect.id}`, effect.reference, false,
          option => value = { ...value, effects: replaceRow(value.effects, effect.id, {
            reference: option.reference,
          }) },
          () => value = { ...value, effects: replaceRow(value.effects, effect.id, { reference: undefined }) })}
        <button class="shell-button" type="button" aria-label={`Rimuovi effetto ${effect.name || index + 1}`}
          onclick={() => removeRow('effects', effect.id)}>Rimuovi effetto</button>
      </div>
    {/each}
    <button id={`${uid}-add-effects`} class="shell-button" type="button" onclick={addEffect}>Aggiungi effetto</button>
  </fieldset>

  <fieldset class="transcription-section">
    <legend>Correzioni del Dungeon Master</legend>
    {#each value.corrections as correction, index (correction.id)}
      <div class="transcription-row">
        <label class="shell-field">
          Campo o titolo
          <input id={`${uid}-row-corrections-${correction.id}`} type="text" autocomplete="off" data-op-ignore required
            placeholder="Ad esempio, Classe armatura" bind:value={() => correction.label,
              label => value = { ...value, corrections: replaceRow(value.corrections, correction.id, { label }) }} />
        </label>
        <label class="shell-field">
          Valore o descrizione
          <textarea rows="3" data-op-ignore required bind:value={() => correction.value,
            text => value = { ...value, corrections: replaceRow(value.corrections, correction.id, { value: text }) }}></textarea>
        </label>
        <button class="shell-button" type="button" aria-label={`Rimuovi correzione ${correction.label || index + 1}`}
          onclick={() => removeRow('corrections', correction.id)}>Rimuovi correzione</button>
      </div>
    {/each}
    <button id={`${uid}-add-corrections`} class="shell-button" type="button" onclick={addCorrection}>Aggiungi correzione</button>
  </fieldset>

  <fieldset class="transcription-section">
    <legend>Riferimenti al Compendium</legend>
    {#if value.references.length}
      <ul class="reference-results">
        {#each value.references as reference (referenceKey(reference))}
          <li class="reference-row">
            <span>{referenceLabel(reference)}</span>
            <button type="button" class="shell-button" aria-label={`Rimuovi riferimento ${referenceLabel(reference)}`}
              onclick={() => unlinkReference('references', () => {
                const key = referenceKey(reference);
                value = { ...value, references: value.references.filter(entry => referenceKey(entry) !== key) };
              })}>Rimuovi</button>
          </li>
        {/each}
      </ul>
    {/if}
    {@render referencePicker('references', 'Aggiungi riferimento', false,
      option => value = { ...value, references: [...value.references, option.reference] })}
  </fieldset>
</fieldset>

{#snippet proficiencyField(key: string, label: string, options: readonly TranscribedProficiencyRank[])}
  <label class="shell-field">
    {label}
    <select value={value.proficiencyRanks?.[key] ?? ''}
      onchange={event => changeProficiency(key, event.currentTarget.value as TranscribedProficiencyRank | '')}>
      <option value="">Non registrata</option>
      {#each options as rank (rank)}<option value={rank}>{rankLabels[rank]}</option>{/each}
    </select>
  </label>
{/snippet}

<style>
  .transcription,
  .transcription-section,
  .transcription-row,
  .reference-field,
  .reference-picker,
  .reference-results {
    display: grid;
    gap: .75rem;
    min-width: 0;
    margin: 0;
  }
  .transcription {
    border: 0;
    padding: 0;
  }
  .transcription-section {
    padding: .8rem;
    border: 1px solid var(--border);
    border-radius: .35rem;
  }
  legend {
    padding-inline: .35rem;
    color: var(--ink);
    font-weight: 600;
  }
  details summary {
    color: var(--ink);
    cursor: pointer;
    font-weight: 600;
  }
  details p {
    margin: var(--space-2) 0;
    color: var(--muted);
  }
  .proficiency-fields {
    border: 0;
    padding: var(--space-2) 0 0;
    margin: var(--space-3) 0 0;
    min-width: 0;
  }
  .proficiency-fields legend { padding: 0; }
  .proficiency-fields .field-grid {
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 12rem), 1fr));
  }
  .field-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 9rem), 1fr));
    gap: .65rem;
    min-width: 0;
  }
  .transcription-row,
  .reference-picker {
    padding: .7rem;
    border: 1px solid var(--border);
    border-radius: .35rem;
    background: var(--surface);
  }
  textarea {
    min-width: 0;
    width: 100%;
    padding: .55rem .65rem;
    border: 1px solid var(--border-strong);
    border-radius: .2rem;
    color: var(--ink);
    background: var(--bg);
    font: 1rem var(--sans);
    resize: vertical;
  }
  .transcription :global(.shell-button) {
    justify-self: start;
    max-width: 100%;
    white-space: normal;
    overflow-wrap: anywhere;
  }
  .reference-row {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    align-items: baseline;
    gap: .5rem;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .reference-results {
    list-style: none;
    padding: 0;
  }
  .reference-picker p {
    margin: 0;
  }
</style>
