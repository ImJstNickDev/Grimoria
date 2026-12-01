<script lang="ts">
  import { tick } from 'svelte';
  import { validateTextInput } from '../ui/text-input';
  import AbilityScores from './AbilityScores.svelte';
  import AdvancementReplacements from './AdvancementReplacements.svelte';
  import { catalogName, referenceKey } from './api';
  import type { BuilderOptions, BuildInput, ChoiceReplacement, EntryRef, Evaluation } from './api';
  import { diagnosticLabel } from './labels';

  let { name, input, targetLevel, evaluation, options, busy = false, onName, onChange, onTargetLevel }: {
    name: string;
    input: BuildInput;
    targetLevel: number;
    evaluation: Evaluation | null;
    options: BuilderOptions;
    busy?: boolean;
    onName: (value: string) => void;
    onChange: (value: BuildInput) => void;
    onTargetLevel: (level: number) => void;
  } = $props();

  type Choice = Evaluation['choices'][number];
  type PrimaryField = 'species' | 'background';
  type InventoryOption = {reference: EntryRef; name: string; kind: string; quantity: number};
  const formId = $props.id();
  const identityFields: {key: PrimaryField; label: string; placeholder: string}[] = [
    {key: 'species', label: 'Specie', placeholder: 'Scegli una specie'},
    {key: 'background', label: 'Background', placeholder: 'Scegli un background'},
  ];
  const possibleLevels = Array.from({length: 20}, (_, index) => index + 1);
  const inventoryKinds = new Set(['armor', 'shield', 'equipment', 'item', 'weapon', 'magic-item']);
  const nameInput = $derived(validateTextInput(name, 100, false));
  const availableClasses = $derived(options.filter(entry => entry.kind === 'class'));
  let selectedLevel = $state(1);
  let levelHeading = $state<HTMLHeadingElement>();
  const reachedLevel = $derived(Math.min(targetLevel, input.classes.length + 1));
  const currentLevel = $derived(Math.min(selectedLevel, reachedLevel));
  const currentClass = $derived(input.classes[currentLevel - 1]);
  const previousClass = $derived(input.classes[currentLevel - 2]);
  const classAtLevel = $derived(evaluation?.levels.find(level => level.level === currentLevel));
  const choices = $derived(evaluation?.choices.filter(choice => choice.level === currentLevel) ?? []);
  const replacements = $derived(evaluation?.replacements?.filter(rule => rule.level === currentLevel) ?? []);
  const catalogEntries = $derived(new Map(options.map(entry => [referenceKey(entry.reference), entry])));
  const choiceNames = $derived(new Map(evaluation?.choices.flatMap(choice => choice.options.flatMap(option =>
    option.entry ? [[referenceKey(option.entry), option.name] as const] : []))));
  const inventory = $derived.by(() => {
    const grantedItems = new Map<string, InventoryOption>();
    for (const grant of evaluation?.grants ?? []) {
      const {kind: benefitKind, entry, quantity} = grant.benefit;
      if (benefitKind !== 'entry' || !entry) continue;
      const key = referenceKey(entry);
      const catalogEntry = catalogEntries.get(key);
      const kind = catalogEntry?.kind ?? entry.entryId.split('.')[0];
      if (!inventoryKinds.has(kind)) continue;
      const existing = grantedItems.get(key);
      if (existing) {
        existing.quantity += quantity ?? 1;
      } else {
        grantedItems.set(key, {
          reference: entry,
          name: catalogEntry?.name ?? choiceNames.get(key) ?? 'Voce del Compendium',
          kind,
          quantity: quantity ?? 1,
        });
      }
    }
    return grantedItems;
  });
  const equipped = $derived(input.equipped ?? []);
  const equippedKeys = $derived(new Set(equipped.map(referenceKey)));
  const staleEquipment = $derived(evaluation ? equipped.filter(reference => !inventory.has(referenceKey(reference))) : []);

  function chooseIdentity(field: PrimaryField, key: string) {
    const reference = options.find(entry => entry.kind === field && referenceKey(entry.reference) === key)?.reference;
    onChange({...input, [field]: reference});
  }

  function changeReplacement(id: string, value: ChoiceReplacement | undefined) {
    const updated = {...input.replacements};
    if (value) updated[id] = value;
    else delete updated[id];
    onChange({...input, replacements: updated});
  }

  function chooseClass(key: string) {
    const reference = availableClasses.find(entry => referenceKey(entry.reference) === key)?.reference;
    const classes = [...input.classes];
    if (reference) {
      classes[currentLevel - 1] = reference;
    } else {
      classes.splice(currentLevel - 1);
    }
    onChange({...input, classes});
  }

  function toggleChoice(choice: Choice, option: Choice['options'][number], checked: boolean) {
    const selected = input.choices[choice.id] ?? [];
    if (checked && (!option.available || (choice.max !== 1 && selected.length >= choice.max))) return;
    const updated = checked
      ? choice.max === 1 ? [option.id] : [...selected, option.id]
      : selected.filter(id => id !== option.id);
    onChange({...input, choices: {...input.choices, [choice.id]: updated}});
  }

  function removeMissingOptions(choice: Choice, visibleIds: Set<string>) {
    const remaining = (input.choices[choice.id] ?? []).filter(id => visibleIds.has(id));
    onChange({...input, choices: {...input.choices, [choice.id]: remaining}});
  }

  function optionReason(option: Choice['options'][number]) {
    return [...new Set(option.issues.map(diagnosticLabel))].join(' · ');
  }

  function chooseTarget(level: number) {
    selectedLevel = Math.min(selectedLevel, level);
    onTargetLevel(level);
  }

  function equip(reference: EntryRef, checked: boolean) {
    const key = referenceKey(reference);
    const kind = inventory.get(key)?.kind;
    const remaining = equipped.filter(item => {
      const itemKey = referenceKey(item);
      return itemKey !== key && (!checked || inventory.get(itemKey)?.kind !== kind);
    });
    onChange({...input, equipped: checked ? [...remaining, reference] : remaining});
  }

  async function visitLevel(level: number) {
    selectedLevel = level;
    await tick();
    levelHeading?.focus();
  }
</script>

<div class="guided-builder">
  <fieldset class="identity" disabled={busy}>
    <legend>Identità e origini</legend>
    <div class="identity-fields">
      <div class="campaign-form identity-name">
        <label for={formId + '-name'}>Nome del personaggio</label>
        <input id={formId + '-name'} value={name} oninput={(event) => onName(event.currentTarget.value)}
          autocomplete="off" data-op-ignore required
          aria-invalid={Boolean(nameInput.error)} aria-describedby={nameInput.error ? formId + '-name-error' : undefined} />
        {#if nameInput.error}<p id={formId + '-name-error'} class="campaign-problem" role="alert">{nameInput.error}</p>{/if}
      </div>
      <div class="campaign-form">
        <label for={formId + '-target'}>Livello iniziale</label>
        <select id={formId + '-target'} value={targetLevel} onchange={(event) => chooseTarget(Number(event.currentTarget.value))}>
          {#each possibleLevels as level (level)}<option value={level}>{level}</option>{/each}
        </select>
      </div>
      {#each identityFields as {key, label, placeholder} (key)}
        {@const available = options.filter(entry => entry.kind === key)}
        {@const reference = input[key]}
        {@const current = reference ? referenceKey(reference) : ''}
        <div class="campaign-form">
          <label for={formId + '-' + key}>{label}</label>
          <select id={formId + '-' + key} value={current} onchange={(event) => chooseIdentity(key, event.currentTarget.value)}>
            <option value="">{available.length ? placeholder : 'Nessuna opzione nei manuali attivi'}</option>
            {#if current && !available.some(entry => referenceKey(entry.reference) === current)}
              <option value={current} disabled>Scelta precedente non disponibile</option>
            {/if}
            {#each available as entry (referenceKey(entry.reference))}
              <option value={referenceKey(entry.reference)}>{entry.name} · {entry.sourceName}</option>
            {/each}
          </select>
        </div>
      {/each}
    </div>
  </fieldset>

  <div class="guided-section">
    <AbilityScores value={input.abilities} disabled={busy} onChange={(abilities) => onChange({...input, abilities})} />
  </div>

  <section class="progression guided-section" aria-labelledby={formId + '-progression'}>
    <header class="progression-header">
      <h3 id={formId + '-progression'}>Progressione</h3>
      <p class="campaign-muted" aria-live="polite">
        {input.classes.length} / {targetLevel} {targetLevel === 1 ? 'livello' : 'livelli'} con classe assegnata
      </p>
    </header>

    {#if targetLevel > 1}
      <nav class="level-picker campaign-actions" aria-label="Livelli di costruzione">
        {#each possibleLevels.slice(0, targetLevel) as level (level)}
          <button type="button" aria-label={'Livello ' + level}
            aria-current={currentLevel === level ? 'step' : undefined} aria-controls={formId + '-level'}
            disabled={busy || level > reachedLevel}
            onclick={() => visitLevel(level)}>{level}</button>
        {/each}
      </nav>
    {/if}

    <div class="level-card" id={formId + '-level'}>
      <h4 tabindex="-1" bind:this={levelHeading}>Livello {currentLevel}</h4>
      <div class="campaign-form class-field">
        <label for={formId + '-class'}>Classe al livello {currentLevel}</label>
        <select id={formId + '-class'} value={currentClass ? referenceKey(currentClass) : ''} disabled={busy}
          onchange={(event) => chooseClass(event.currentTarget.value)}>
          <option value="" disabled>{availableClasses.length ? 'Scegli una classe' : 'Nessuna classe nei manuali attivi'}</option>
          {#if currentClass && !availableClasses.some(entry => referenceKey(entry.reference) === referenceKey(currentClass))}
            <option value={referenceKey(currentClass)} disabled>Classe precedente non disponibile</option>
          {/if}
          {#each availableClasses as entry (referenceKey(entry.reference))}
            <option value={referenceKey(entry.reference)}>{entry.name} · {entry.sourceName}</option>
          {/each}
        </select>
        {#if previousClass && !currentClass && availableClasses.some(entry => referenceKey(entry.reference) === referenceKey(previousClass))}
          <button type="button" disabled={busy} onclick={() => chooseClass(referenceKey(previousClass))}>
            Continua con {catalogName(previousClass, options)}
          </button>
        {/if}
      </div>
      {#if currentClass && classAtLevel && referenceKey(classAtLevel.class) === referenceKey(currentClass) && currentLevel > 1}
        <p class="campaign-muted class-level">{catalogName(currentClass, options)} · livello di classe {classAtLevel.classLevel}</p>
      {/if}

      {#each choices as choice (choice.id)}
        {@const selected = input.choices[choice.id] ?? []}
        {@const visibleIds = new Set(choice.options.map(option => option.id))}
        {@const missingCount = selected.filter(id => !visibleIds.has(id)).length}
        <fieldset class="group" disabled={busy}>
          <legend>{choice.label}</legend>
          <p class="group-rule campaign-muted">
            {#if choice.min === choice.max}
              {choice.max === 1 ? 'Scegli un’opzione' : 'Scegli ' + choice.max + ' opzioni'}
            {:else}
              Scegli da {choice.min} a {choice.max} opzioni
            {/if}
            <span aria-live="polite">{selected.length} / {choice.max} selezionate</span>
          </p>
          {#if missingCount}
            <div class="campaign-actions missing-options">
              <span class="campaign-muted" role="status">{missingCount === 1 ? 'Una selezione non è più disponibile.' : missingCount + ' selezioni non sono più disponibili.'}</span>
              <button type="button" onclick={() => removeMissingOptions(choice, visibleIds)}>Rimuovi {missingCount === 1 ? 'la selezione' : 'le selezioni'}</button>
            </div>
          {/if}
          {#if choice.options.length === 0}
            <p class="campaign-muted">Nessuna opzione disponibile per questa scelta.</p>
          {:else}
            <div class="choice-options">
              {#each choice.options as option (option.id)}
                {@const checked = selected.includes(option.id)}
                {@const atLimit = choice.max !== 1 && selected.length >= choice.max}
                <label class="choice-option">
                  <input type="checkbox" {checked} disabled={!checked && (!option.available || atLimit)}
                    onchange={(event) => toggleChoice(choice, option, event.currentTarget.checked)} />
                  <span>
                    <span class="option-name">{option.name}</span>
                    {#if option.issues.length}<small>{optionReason(option)}</small>{/if}
                  </span>
                </label>
              {/each}
            </div>
          {/if}
        </fieldset>
      {:else}
        {#if !replacements.length && currentClass && classAtLevel && referenceKey(classAtLevel.class) === referenceKey(currentClass)}
          <p class="campaign-muted class-level">Nessuna scelta aggiuntiva a questo livello.</p>
        {/if}
      {/each}
      {#each replacements as rule (rule.id)}
        <AdvancementReplacements {rule} value={input.replacements?.[rule.id]} disabled={busy}
          onChange={(value) => changeReplacement(rule.id, value)} />
      {/each}
      {#if targetLevel > 1}
        <div class="campaign-actions level-actions">
          {#if currentLevel > 1}
            <button type="button" disabled={busy} onclick={() => visitLevel(currentLevel - 1)}>Livello precedente</button>
          {/if}
          {#if currentLevel < targetLevel}
            <button type="button" disabled={busy || !currentClass} onclick={() => visitLevel(currentLevel + 1)}>Prossimo livello</button>
          {/if}
        </div>
      {/if}
    </div>
  </section>

  {#if inventory.size || staleEquipment.length}
    <div class="guided-section">
      <fieldset class="equipment" disabled={busy}>
        <legend>Equipaggiamento iniziale</legend>
        <ul class="inventory">
          {#each inventory as [key, item] (key)}
            <li>
              <span>{item.name}{#if item.quantity > 1} × {item.quantity}{/if}</span>
              {#if item.kind === 'armor' || item.kind === 'shield'}
                <label class="equip">
                  <input type="checkbox" checked={equippedKeys.has(key)} aria-label={'Equipaggia ' + item.name}
                    onchange={(event) => equip(item.reference, event.currentTarget.checked)} />
                  Equipaggia
                </label>
              {/if}
            </li>
          {/each}
          {#each staleEquipment as item (referenceKey(item))}
            {@const label = catalogEntries.get(referenceKey(item))?.name ?? 'Oggetto precedente'}
            <li>
              <span>{label} · da rimuovere</span>
              <div class="campaign-actions">
                <button type="button" aria-label={'Rimuovi ' + label} onclick={() => equip(item, false)}>Rimuovi</button>
              </div>
            </li>
          {/each}
        </ul>
      </fieldset>
    </div>
  {/if}
</div>

<style>
  .guided-builder {
    display: grid;
    gap: clamp(1.05rem, 3vw, 1.65rem);
    min-width: 0;
    container: guided / inline-size;
  }

  fieldset {
    min-width: 0;
    margin: 0;
    padding: 0;
    border: 0;
  }

  .identity legend,
  .equipment legend,
  .progression h3 {
    margin: 0 0 .65rem;
    padding: 0;
    font: 1.65rem/1.1 var(--heading);
  }

  .identity-fields {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: .75rem;
  }

  @container guided (width < 27rem) {
    .identity-fields {
      grid-template-columns: 1fr;
    }
  }

  .identity-name {
    align-content: start;
  }

  .guided-section {
    padding-top: clamp(.85rem, 2.5vw, 1.25rem);
    border-block-start: 1px solid var(--border);
  }

  .progression {
    display: grid;
    gap: .75rem;
    min-width: 0;
  }

  .progression-header {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: .4rem 1rem;
  }

  .progression-header :where(h3, p) {
    margin: 0;
  }

  .progression-header p,
  .class-level {
    font-size: .85rem;
  }

  .level-picker button {
    min-width: 2.75rem;
    padding-inline: .5rem;
    font-variant-numeric: tabular-nums;
  }

  .level-picker button[aria-current='step'] {
    border-color: var(--gold);
    color: var(--bg);
    background: var(--gold);
  }

  .level-card {
    display: grid;
    gap: .75rem;
    min-width: 0;
    padding: clamp(.65rem, 2.5vw, 1rem);
    border: 1px solid var(--border);
    border-radius: .4rem;
    background: var(--raised);
  }

  .level-card h4 {
    width: fit-content;
    margin: 0;
    padding-block: .1rem;
    font: 1.35rem/1.1 var(--heading);
  }

  .class-field {
    max-width: 27rem;
  }

  .class-level {
    margin: 0;
  }

  .group {
    border: 1px solid var(--border);
    border-radius: .4rem;
    padding: .55rem;
  }

  .group legend {
    max-width: 100%;
    padding: 0 .3rem;
    color: var(--ink);
    font-weight: 650;
    overflow-wrap: anywhere;
  }

  .group-rule {
    display: flex;
    gap: .2rem .55rem;
    flex-wrap: wrap;
    justify-content: space-between;
    margin: 0 0 .5rem;
    font-size: .82rem;
  }

  .missing-options {
    margin-block-end: .5rem;
    font-size: .83rem;
  }

  .choice-options {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 12rem), 1fr));
    gap: .35rem;
  }

  .choice-option {
    display: flex;
    align-items: center;
    gap: .5rem;
    min-width: 0;
    min-height: 2.75rem;
    padding: .4rem .5rem;
    border: 1px solid var(--border);
    border-radius: .35rem;
    background: var(--surface);
    color: var(--ink);
    font-size: .88rem;
    line-height: 1.3;
    overflow-wrap: anywhere;
  }

  .choice-option:has(input:checked) {
    border-color: color-mix(in srgb, var(--gold) 68%, var(--border));
  }

  .choice-option:has(input:disabled) {
    color: var(--muted);
  }

  .choice-option input {
    flex: none;
    width: 1rem;
    height: 1rem;
    margin: 0;
    accent-color: var(--gold);
  }

  .choice-option small {
    display: block;
    margin-block-start: .2rem;
    color: var(--muted);
    font-size: .77rem;
  }

  .level-actions {
    justify-content: space-between;
  }

  .inventory {
    display: grid;
    gap: .35rem;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .inventory li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: .35rem .7rem;
    flex-wrap: wrap;
    min-height: 2.75rem;
    padding: .35rem .55rem;
    border-block-end: 1px solid var(--border);
    overflow-wrap: anywhere;
  }

  .equip {
    display: flex;
    align-items: center;
    gap: .35rem;
    min-height: 2.75rem;
    font-size: .88rem;
    color: var(--muted);
  }

  .equip input {
    width: 1rem;
    height: 1rem;
    margin: 0;
    accent-color: var(--gold);
  }
</style>
