<script lang="ts">
  import { tick, type Snippet } from 'svelte';
  import TypedFields from './TypedFields.svelte';
  import { defaultData, editableKinds, kindLabel } from './fields/schema';
  import { entryIdentifier, identifierPattern, sourcePattern } from './model';
  import type { CatalogReference, Entry, Translation } from './model';

  let { entry = $bindable(), newDraft, readonly, references, sources, referenceLookup }: {
    entry: Entry;
    newDraft: boolean;
    readonly: boolean;
    references: CatalogReference[];
    sources: string[];
    referenceLookup: Snippet;
  } = $props();

  const uid = $props.id();
  let language = $state('it');
  let automaticId = $state(true);
  let illustrationHeading = $state<HTMLHeadingElement>();
  const emptyTranslation: Translation = {name: '', description: '', aliases: []};
  const translation = $derived(entry.translations[language] ?? emptyTranslation);
  const relationKinds = [
    {id: 'references', label: 'Riferimento'},
    {id: 'variantOf', label: 'Variante di'},
    {id: 'prerequisite', label: 'Prerequisito'},
    {id: 'grants', label: 'Concede'},
    {id: 'revisionOf', label: 'Revisione di'},
    {id: 'addToSpellList', label: 'Aggiunge alla lista incantesimi'},
  ];

  function updateId() {
    if (newDraft && automaticId) {
      entry.id = entryIdentifier(entry.kind, entry.source, entry.translations.it?.name || entry.translations.en?.name || '');
    }
  }

  function changeKind(event: Event) {
    entry.kind = (event.currentTarget as HTMLSelectElement).value;
    entry.data = defaultData(entry.kind);
    if (entry.kind !== 'species' && entry.kind !== 'lineage') delete entry.thumbnail;
    updateId();
  }

  async function removeIllustration(index: number) {
    entry.illustrations?.splice(index, 1);
    await tick();
    illustrationHeading?.focus();
  }

  function changeTranslation<K extends keyof Translation>(key: K, value: Translation[K]) {
    entry.translations[language] = {...translation, [key]: value};
    if (key === 'name') updateId();
  }
</script>

<div class="brew-section">
  <h3>Identità</h3>
  <div class="brew-grid">
    <label class="shell-field">
      Categoria
      <select value={entry.kind} onchange={changeKind} disabled={readonly || !newDraft}>
        {#each editableKinds as kind (kind)}
          <option value={kind}>{kindLabel(kind)}</option>
        {/each}
      </select>
    </label>
    <label class="shell-field">
      Fonte
      <input value={entry.source} oninput={(event) => {
        entry.source = event.currentTarget.value;
        updateId();
      }} maxlength="256" pattern={sourcePattern} list={`${uid}-sources`} placeholder="es. cronache" disabled={readonly} />
      <datalist id={`${uid}-sources`}>
        {#each sources as source (source)}<option value={source}></option>{/each}
      </datalist>
    </label>
    <label class="shell-field">
      Identificativo catalogo
      <input value={entry.id} oninput={(event) => {
        automaticId = false;
        entry.id = event.currentTarget.value;
      }} maxlength="256" pattern={identifierPattern} placeholder="categoria.fonte.nome" disabled={readonly} />
    </label>
    <label class="shell-field">
      Revisione della voce
      <input type="number" min="1" max="2147483647" step="1" value={entry.revision} oninput={(event) => {
        entry.revision = event.currentTarget.value ? event.currentTarget.valueAsNumber : 1;
      }} disabled={readonly} />
    </label>
    <label class="shell-field">
      Visibilità dopo la pubblicazione
      <select bind:value={entry.visibility} disabled={readonly}>
        <option value="dm">Solo Dungeon Master</option>
        <option value="public">Partecipanti autorizzati</option>
      </select>
    </label>
  </div>
</div>

<div class="brew-section">
  <h3>Testi della voce</h3>
  <div class="brew-grid">
    <label class="shell-field">
      Lingua del testo
      <select bind:value={language}>
        <option value="it">Italiano</option>
        <option value="en">Inglese</option>
        {#each Object.keys(entry.translations).filter((locale) => locale !== 'it' && locale !== 'en') as locale (locale)}
          <option value={locale}>{locale}</option>
        {/each}
      </select>
    </label>
    <label class="shell-field">
      Nome
      <input value={translation.name} oninput={(event) => changeTranslation('name', event.currentTarget.value)} disabled={readonly} />
    </label>
  </div>
  {#if !entry.translations.en?.name && !readonly}
    <p class="shell-hint">Per pubblicare, compila il nome in inglese.</p>
  {/if}
  <label class="shell-field">
    Descrizione
    <textarea rows="4" value={translation.description} oninput={(event) => changeTranslation('description', event.currentTarget.value)} disabled={readonly}></textarea>
  </label>
  <label class="shell-field">
    Nomi alternativi
    <textarea rows="2" value={(translation.aliases ?? []).join('\n')} onchange={(event) => changeTranslation('aliases', event.currentTarget.value.split('\n').map(alias => alias.trim()).filter(Boolean))} disabled={readonly} aria-describedby={`${uid}-aliases-hint`}></textarea>
  </label>
  <span class="shell-hint" id={`${uid}-aliases-hint`}>Scrivi un nome per riga.</span>
  {#if entry.translations[language] && !readonly}
    <div><button class="shell-button shell-plain" type="button" onclick={() => {
      delete entry.translations[language];
      language = 'it';
      updateId();
    }}>Rimuovi il testo in questa lingua</button></div>
  {/if}
</div>

{#if entry.illustrations}
  <section class="brew-section" aria-labelledby={`${uid}-illustrations`}>
    <h3 id={`${uid}-illustrations`} tabindex="-1" bind:this={illustrationHeading}>Illustrazioni</h3>
    {#if entry.illustrations.length}
      <ul class="brew-reference-list">
        {#each entry.illustrations as illustration, index}
          {@const locale = illustration.alt?.[language] ? language : 'en'}
          <li class="brew-illustration">
            <span id={`${uid}-caption-${index}`} lang={locale}>
              {illustration.alt?.[locale] ?? illustration.path}
            </span>
            {#if !readonly}
              <button class="shell-button shell-plain" type="button" aria-label="Rimuovi illustrazione"
                aria-describedby={`${uid}-caption-${index}`} onclick={() => removeIllustration(index)}>Rimuovi</button>
            {/if}
          </li>
        {/each}
      </ul>
    {:else}
      <p class="shell-hint">Nessuna illustrazione nella bozza.</p>
    {/if}
  </section>
{/if}

{#if entry.thumbnail}
  <section class="brew-section" aria-labelledby={`${uid}-thumbnail`}>
    <h3 id={`${uid}-thumbnail`}>Miniatura</h3>
    <p class="shell-hint">Miniatura ereditata dalla voce di origine.</p>
    {#if !readonly}
      <button class="shell-button shell-plain" type="button" onclick={() => delete entry.thumbnail}>
        Rimuovi miniatura
      </button>
    {/if}
  </section>
{/if}

<div class="brew-section">
  <h3>Dati di gioco</h3>
  {#if readonly}
    <fieldset disabled class="brew-reset">
      <TypedFields kind={entry.kind} data={entry.data} {references} onChange={() => {}} />
    </fieldset>
  {:else}
    {@render referenceLookup()}
    <TypedFields kind={entry.kind} data={entry.data} {references} onChange={(data) => entry.data = data} />
  {/if}
</div>

<div class="brew-section">
  <h3>Relazioni di catalogo</h3>
  {#if !entry.relations.length}
    <p class="shell-hint">Nessuna relazione.</p>
  {/if}
  {#each entry.relations as relation, index}
    <div class="brew-grid brew-relation">
      <label class="shell-field">
        Tipo della relazione {index + 1}
        <select bind:value={relation.kind} disabled={readonly}>
          {#each relationKinds as kind (kind.id)}<option value={kind.id}>{kind.label}</option>{/each}
          {#if !relationKinds.some(({id}) => id === relation.kind)}
            <option value={relation.kind}>{relation.kind}</option>
          {/if}
        </select>
      </label>
      <label class="shell-field">
        Voce della relazione {index + 1}
        <input bind:value={relation.target} list={`${uid}-references`} placeholder="Identificativo catalogo" disabled={readonly} />
      </label>
      {#if !readonly}
        <button class="shell-button" type="button" aria-label={`Rimuovi relazione ${index + 1}`} onclick={() => entry.relations.splice(index, 1)}>Rimuovi</button>
      {/if}
    </div>
  {/each}
  <datalist id={`${uid}-references`}>
    {#each references as reference (reference.id)}<option value={reference.id}>{reference.name}</option>{/each}
  </datalist>
  {#if !readonly}
    <div><button class="shell-button shell-plain" type="button" onclick={() => entry.relations.push({kind: 'references', target: ''})}>Aggiungi relazione</button></div>
  {/if}
</div>
