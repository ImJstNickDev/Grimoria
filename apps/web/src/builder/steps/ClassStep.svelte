<script lang="ts">
  import { catalogName, referenceKey } from '../api';
  import type { BuildInput, EntryRef } from '../api';
  import { diagnosticLabel } from '../labels';
  import { classAllocations, sameEntry } from '../origin-progression';
  import type { StepProps } from '../step-types';
  import ChoiceCards from './ChoiceCards.svelte';
  import ChoiceField from './ChoiceField.svelte';
  import { catalogCard } from './choice-cards';
  import EntryDetails from './EntryDetails.svelte';
  import OptionDescription from './OptionDescription.svelte';

  let {campaignId, catalogRevision, catalogLoading, catalogUnavailable, input, evaluation, options, disabled, pending, targetLevel, multiclass,
    onChange, onTargetLevel, onMulticlass}: StepProps & {
    targetLevel: number;
    multiclass: boolean;
    onMulticlass: (active: boolean, build?: BuildInput) => void;
    onTargetLevel: (level: number, build?: BuildInput) => void;
  } = $props();

  const id = $props.id();
  const levels = Array.from({length: 20}, (_, index) => index + 1);
  let reducedFrom = $state<number | null>(null);
  let editingLevel = $state(1);
  const initialClass = $derived(input.classes[0]);
  const editLevel = $derived(multiclass ? Math.min(editingLevel, targetLevel, input.classes.length + 1) : 1);
  const selected = $derived(input.classes[editLevel - 1]);
  const selectedKey = $derived(selected ? referenceKey(selected) : undefined);
  const awaitingLabel = $derived(evaluation?.references?.some(reference => sameEntry(reference, selected)) ?? false);
  const classProblems = $derived(!pending ? evaluation?.issues
    .filter(issue => issue.path === `/classes/${editLevel - 1}`).map(diagnosticLabel) ?? [] : []);
  const availableClasses = $derived(options.filter(entry => entry.kind === 'class' && entry.selectable !== false));
  const cards = $derived(options.filter(entry => entry.kind === 'class' && (entry.selectable !== false || sameEntry(entry.reference, selected)))
    .map(entry => ({
      ...catalogCard(entry, entry.selectable !== false),
      problem: sameEntry(entry.reference, selected) ? [...new Set(classProblems)].join(' · ') : undefined,
    })));
  const groups = $derived([{
    id: 'class', label: editLevel === 1 ? 'Classe iniziale' : `Classe al livello ${editLevel}`,
    cards, selected: selectedKey,
  }]);
  const classChoices = $derived(!pending ? evaluation?.choices.filter(choice => choice.step === 'class' && !choice.subclass) ?? [] : []);
  const futureUnlocks = $derived(!pending ? evaluation?.subclassUnlocks?.flatMap(unlock => {
    const level = evaluation?.classLevels.find(item => sameEntry(item.class, unlock.class))?.level ?? 0;
    const next = unlock.classLevels.find(value => value > level);
    if (!next || sameEntry(unlock.class, selected)
      || evaluation?.choices.some(choice => choice.subclass && sameEntry(choice.source, unlock.class))) return [];
    return [{name: catalogName(unlock.class, options), level: next, class: unlock.class}];
  }) ?? [] : []);

  function chooseTarget(level: number) {
    reducedFrom = level < targetLevel ? targetLevel : null;
    onTargetLevel(level, {...input, classes: classAllocations(input.classes, level, multiclass)});
  }

  function toggleMulticlass(active: boolean) {
    editingLevel = 1;
    const build = !active ? {...input, classes: classAllocations(input.classes, targetLevel, false)} : undefined;
    onMulticlass(active, build);
  }

  function chooseClass(reference: EntryRef | undefined) {
    if (!reference || !availableClasses.some(entry => sameEntry(entry.reference, reference))) return;
    const classes = input.classes.slice();
    classes[editLevel - 1] = reference;
    onChange({...input, classes: classAllocations(classes, targetLevel, multiclass, reference)});
  }

  function declaredUnlock(data: Record<string, unknown>) {
    return Array.isArray(data.levels) ? data.levels.find(row => row && typeof row.level === 'number'
      && Array.isArray(row.subclasses) && row.subclasses.length)?.level : undefined;
  }

</script>

<div class="builder-sections">
  <div class="class-fields">
    <div class="campaign-form">
      <label for={id + '-level'}>Livello del personaggio</label>
      <select id={id + '-level'} value={targetLevel} {disabled}
        onchange={(event) => chooseTarget(Number(event.currentTarget.value))}>
        {#each levels as level (level)}<option value={level}>{level}</option>{/each}
      </select>
    </div>
    {#if initialClass}
      <label class="class-toggle">
        <input type="checkbox" checked={multiclass} {disabled}
          onchange={(event) => toggleMulticlass(event.currentTarget.checked)} />
        Distribuisci i livelli tra più classi
      </label>
    {/if}
  </div>

  {#if initialClass && multiclass && targetLevel > 1}
    <div class="campaign-form">
      <label for={id + '-edit-level'}>Modifica la classe per livello</label>
      <select id={id + '-edit-level'} value={editLevel} {disabled}
        onchange={(event) => { editingLevel = Number(event.currentTarget.value); }}>
        {#each levels.slice(0, Math.min(targetLevel, input.classes.length + 1)) as level (level)}
          <option value={level}>Livello {level}{input.classes[level - 1] ? ` · ${catalogName(input.classes[level - 1], options)}` : ''}</option>
        {/each}
      </select>
      <p class="campaign-muted">{input.classes.length} / {targetLevel} livelli assegnati</p>
    </div>
  {:else if initialClass && input.classes.length < targetLevel}
    <button type="button" {disabled} onclick={() => onChange({...input, classes: classAllocations(input.classes, targetLevel, false)})}>
      Assegna i livelli rimanenti a {catalogName(initialClass, options)}
    </button>
  {/if}

  {#if selected && !cards.some(card => card.id === selectedKey) && !pending && !catalogLoading && !catalogUnavailable}
    <p class={awaitingLabel ? 'campaign-muted' : 'campaign-problem'} role="status">
      {awaitingLabel ? 'Caricamento della classe salvata…' : 'La classe precedentemente scelta richiede una nuova selezione.'}
    </p>
  {/if}
  <ChoiceCards {campaignId} {catalogRevision} {groups} {disabled} {catalogLoading} {catalogUnavailable} side="right" grid initialInspector onChoose={(card) => chooseClass(card.reference)}>
    {#snippet inspector(card, _group, expanded)}
      {@const reference = card.reference!}
      {@const row = !pending ? evaluation?.classLevels.find(item => sameEntry(item.class, reference)) : undefined}
      {@const hitDie = !pending ? evaluation?.levels.find(item => sameEntry(item.class, reference))?.hitDie : undefined}
      {@const unlocks = !pending ? evaluation?.subclassUnlocks?.find(item => sameEntry(item.class, reference))?.classLevels ?? [] : []}
      {@const futureUnlock = unlocks.find(level => level > (row?.level ?? 0))}
      <section class="builder-card" aria-label={'Dati della classe ' + card.name}>
        <h3 class="builder-section-title">{card.name}</h3>
        {#if pending && card.id === selectedKey}<p class="campaign-muted" role="status">Aggiornamento dei livelli di classe…</p>{/if}
        {#if row}<p class="campaign-muted">Livello di classe {row.level} · Personaggio di livello {targetLevel}</p>{/if}
        {#if hitDie}<p>Dado Vita d{hitDie}</p>{/if}
        {#if futureUnlock}<p>Sottoclasse disponibile al livello di classe {futureUnlock}.</p>
        {:else if unlocks.length}<p>Sottoclasse al livello di classe {unlocks.join(' o ')}.</p>{/if}
        {#if expanded}
          <EntryDetails {campaignId} {catalogRevision} {reference} showMetadata={false} showFacts={false} factsFirst>
            {#snippet children(detail)}
              {@const unlock = declaredUnlock(detail.data)}
              {#if !hitDie && typeof detail.data.hitDie === 'string'}<p>Dado Vita {detail.data.hitDie}</p>{/if}
              {#if unlock && !unlocks.length}<p>Sottoclasse al livello di classe {unlock}.</p>{/if}
            {/snippet}
          </EntryDetails>
        {/if}
      </section>
    {/snippet}
  </ChoiceCards>

  {#if reducedFrom !== null}
    <p class="campaign-feedback" role="status">Livello ridotto da {reducedFrom} a {targetLevel}. Controlla le scelte segnalate nelle tappe successive.</p>
  {/if}
  {#each futureUnlocks as unlock (referenceKey(unlock.class))}
    <p class="campaign-muted">{unlock.name} · Sottoclasse disponibile al livello di classe {unlock.level}.</p>
  {/each}
  {#each classChoices as choice (choice.id)}
    <ChoiceField {choice} {input} {onChange} {disabled} {pending}>
      {#snippet optionDetail(option)}<OptionDescription {campaignId} {catalogRevision} {option} />{/snippet}
    </ChoiceField>
  {/each}
</div>

<style>
  .class-fields {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 14rem), 1fr));
    gap: .75rem 1rem;
  }
  .class-toggle { display: flex; align-items: center; gap: .55rem; justify-self: start; min-height: 44px; }
  .campaign-form select { min-height: 44px; }
  .campaign-form p { margin: 0; }
</style>
