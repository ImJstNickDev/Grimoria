<script lang="ts">
  import { catalogName, referenceKey } from '../api';
  import type { BuildInput } from '../api';
  import { diagnosticLabel } from '../labels';
  import { classAllocations, sameEntry } from '../origin-progression';
  import type { StepProps } from '../step-types';
  import ChoiceField from './ChoiceField.svelte';
  import EntryDetails from './EntryDetails.svelte';
  import OptionDescription from './OptionDescription.svelte';

  let {campaignId, catalogRevision, input, evaluation, options, disabled, pending, targetLevel, multiclass,
    onChange, onTargetLevel, onMulticlass}: StepProps & {
    targetLevel: number;
    multiclass: boolean;
    onMulticlass: (active: boolean, build?: BuildInput) => void;
    onTargetLevel: (level: number, build?: BuildInput) => void;
  } = $props();

  const id = $props.id();
  const levels = Array.from({length: 20}, (_, index) => index + 1);
  let reducedFrom = $state<number | null>(null);
  let openClass = $state('');
  const availableClasses = $derived(options.filter(entry => entry.kind === 'class' && entry.selectable !== false));
  const distinctClasses = $derived([...new Map(input.classes.map(reference => [referenceKey(reference), reference])).values()]);
  const classIssues = $derived(evaluation?.issues.filter(issue => /^\/classes\/\d+$/.test(issue.path)) ?? []);
  const initialClass = $derived(input.classes[0]);

  function chooseTarget(level: number) {
    reducedFrom = level < targetLevel ? targetLevel : null;
    onTargetLevel(level, {...input, classes: classAllocations(input.classes, level, multiclass)});
  }

  function toggleMulticlass(active: boolean) {
    const build = !active ? {...input, classes: classAllocations(input.classes, targetLevel, false)} : undefined;
    onMulticlass(active, build);
  }

  function chooseClass(level: number, key: string) {
    const reference = availableClasses.find(entry => referenceKey(entry.reference) === key)?.reference;
    let classes = input.classes.slice();
    if (!reference) classes.splice(level - 1);
    else if (!multiclass) classes = classAllocations(classes, targetLevel, false, reference);
    else classes[level - 1] = reference;
    onChange({...input, classes});
  }
</script>

{#snippet classSelect(level: number, label: string)}
  {@const selected = input.classes[level - 1]}
  {@const key = selected ? referenceKey(selected) : ''}
  <div class="campaign-form">
    <label for={id + '-class-' + level}>{label}</label>
    <select id={id + '-class-' + level} value={key} {disabled}
      onchange={(event) => chooseClass(level, event.currentTarget.value)}>
      <option value="">{availableClasses.length ? 'Scegli una classe' : 'Nessuna classe nei manuali attivi'}</option>
      {#if key && !availableClasses.some(entry => sameEntry(entry.reference, selected))}
        <option value={key} disabled>{selected ? catalogName(selected, options) : 'Scelta precedente non disponibile'}</option>
      {/if}
      {#each availableClasses as entry (referenceKey(entry.reference))}
        <option value={referenceKey(entry.reference)}>{entry.name} · {entry.sourceName} ({entry.edition})</option>
      {/each}
    </select>
  </div>
{/snippet}

<div class="builder-sections">
  <div class="class-fields">
    {@render classSelect(1, 'Classe iniziale')}
    <div class="campaign-form">
      <label for={id + '-level'}>Livello del personaggio</label>
      <select id={id + '-level'} value={targetLevel} {disabled}
        onchange={(event) => chooseTarget(Number(event.currentTarget.value))}>
        {#each levels as level (level)}<option value={level}>{level}</option>{/each}
      </select>
    </div>
  </div>

  {#if initialClass}
    <label class="class-toggle">
      <input type="checkbox" checked={multiclass} {disabled}
        onchange={(event) => toggleMulticlass(event.currentTarget.checked)} />
      Distribuisci i livelli tra più classi
    </label>
    {#if multiclass && targetLevel > 1}
      <div class="class-fields">
        {#each levels.slice(1, Math.min(targetLevel, input.classes.length + 1)) as level (level)}
          {@render classSelect(level, `Classe al livello ${level}`)}
        {/each}
      </div>
      <p class="campaign-muted">{input.classes.length} / {targetLevel} livelli assegnati</p>
    {:else if input.classes.length < targetLevel}
      <button type="button" {disabled} onclick={() => onChange({...input, classes: classAllocations(input.classes, targetLevel, false)})}>
        Assegna i livelli rimanenti a {catalogName(initialClass, options)}
      </button>
    {/if}
  {/if}

  {#if reducedFrom !== null}
    <p class="campaign-feedback" role="status">Livello ridotto da {reducedFrom} a {targetLevel}. Controlla le scelte segnalate nelle tappe successive.</p>
  {/if}
  {#if !pending && classIssues.length}
    <ul class="builder-issues" aria-label="Requisiti delle classi">
      {#each classIssues as issue}
        <li>Livello {Number(issue.path.split('/').at(-1)) + 1} · {diagnosticLabel(issue)}</li>
      {/each}
    </ul>
  {/if}

  {#each distinctClasses as reference (referenceKey(reference))}
    {@const row = evaluation?.classLevels.find(item => sameEntry(item.class, reference))}
    {@const unlocks = evaluation?.subclassUnlocks?.find(item => sameEntry(item.class, reference))?.classLevels ?? []}
    {@const choices = evaluation?.choices.filter(choice => choice.step === 'class' && sameEntry(choice.source, reference)
      && sameEntry(input.classes[choice.level - 1], reference)) ?? []}
    {@const futureUnlocks = unlocks.filter(level => level > (row?.level ?? 0))}
    {@const key = referenceKey(reference)}
    <section class="builder-card" aria-label={catalogName(reference, options)}>
      <h4>{catalogName(reference, options)}{#if row && !pending} · livello di classe {row.level}{/if}</h4>
      <details class="builder-details" name={id + '-class-detail'} ontoggle={(event) => {
        if (event.currentTarget.open) openClass = key;
        else if (openClass === key) openClass = '';
      }}>
        <summary>Dettagli della classe</summary>
        {#if openClass === key}<EntryDetails {campaignId} {catalogRevision} {reference} />{/if}
      </details>
      {#if !pending && futureUnlocks.length && !choices.some(choice => evaluation?.retainedChoices[choice.id]?.length)}
        <p class="campaign-muted">Sottoclasse disponibile al livello di classe {futureUnlocks.join(' o ')}.</p>
      {/if}
      {#each choices as choice (choice.id)}
        {@const classLevel = evaluation?.levels.find(level => level.level === choice.level)?.classLevel ?? 0}
        <ChoiceField {choice} {input} {onChange} {disabled} {pending}>
          {#snippet optionDetail(option)}
            <OptionDescription {campaignId} {catalogRevision} {option} progress={option.entry?.entryId.startsWith('subclass.')
              ? {classLevel: row?.level ?? classLevel, unlock: classLevel} : undefined} />
          {/snippet}
        </ChoiceField>
      {/each}
    </section>
  {/each}
</div>

<style>
  .class-fields {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 15rem), 1fr));
    gap: .8rem 1rem;
  }
  .class-toggle { display: flex; align-items: center; gap: .55rem; justify-self: start; }
</style>
