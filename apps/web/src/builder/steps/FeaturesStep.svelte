<script lang="ts">
  import AdvancementReplacements from '../AdvancementReplacements.svelte';
  import { catalogName, referenceKey } from '../api';
  import type { ChoiceReplacement, EntryRef, Grant } from '../api';
  import { sameEntry } from '../origin-progression';
  import type { StepProps } from '../step-types';
  import ChoiceField from './ChoiceField.svelte';
  import EntryDetails from './EntryDetails.svelte';
  import OptionDescription from './OptionDescription.svelte';
  import ProgressionPreview from './ProgressionPreview.svelte';

  let {campaignId, catalogRevision, input, evaluation, options, disabled, pending, onChange}: StepProps = $props();
  const id = $props.id();
  const levels = $derived(evaluation?.levels.filter(row => sameEntry(row.class, input.classes[row.level - 1])) ?? []);
  const classRows = $derived(evaluation?.classLevels.filter(row => input.classes.some(entry => sameEntry(row.class, entry))) ?? []);
  const subclassChoices = $derived(evaluation?.choices.filter(choice => choice.step === 'class' &&
    classRows.some(row => sameEntry(row.class, choice.source)) &&
    choice.options.some(option => option.entry?.entryId.startsWith('subclass.'))) ?? []);
  const featureChoices = $derived(evaluation?.choices.filter(choice => choice.step === 'features') ?? []);
  const selectedOptions = $derived(new Set((evaluation?.choices ?? []).flatMap(choice => choice.options
    .filter(option => (evaluation?.retainedChoices[choice.id] ?? []).includes(option.id))
    .flatMap(option => [option.entry, ...(option.benefits ?? []).map(benefit => benefit.entry)]
      .flatMap(entry => entry ? [`${choice.level}/${referenceKey(entry)}`] : [])))));
  const selectedSubclass = $derived(subclassChoices.flatMap(choice => choice.options
    .filter(option => option.entry && (evaluation?.retainedChoices[choice.id] ?? []).includes(option.id))
    .flatMap(option => option.entry ? [{reference: option.entry, choice}] : [])));
  const featureKinds = new Set(['class', 'subclass', 'feature', 'trait', 'feat', 'option', 'resource', 'progression']);
  const featureGrants = $derived.by(() => {
    const sources = new Set(classRows.map(row => referenceKey(row.class)));
    const eligible = (evaluation?.grants ?? []).filter(grant => {
      const entry = grant.benefit.entry;
      return entry ? grant.benefit.kind !== 'proficiency' && featureKinds.has(entry.entryId.split('.')[0]) : grant.benefit.kind === 'rule';
    });
    const related = new Set<Grant>();
    let changed = true;
    while (changed) {
      changed = false;
      for (const grant of eligible) {
        if (related.has(grant) || (!sources.has(referenceKey(grant.source)) &&
          !grant.alsoGrantedBy?.some(origin => sources.has(referenceKey(origin.source))))) continue;
        related.add(grant);
        if (grant.benefit.entry) sources.add(referenceKey(grant.benefit.entry));
        changed = true;
      }
    }
    return [...related].map(grant => ({
      grant,
      levels: [grant, ...(grant.alsoGrantedBy ?? [])].filter(origin => sources.has(referenceKey(origin.source)))
        .map(origin => origin.level),
    }));
  });

  let openDetail = $state('');

  function name(reference: EntryRef) {
    return catalogName(reference, options);
  }

  function toggle(key: string, open: boolean) {
    if (open) openDetail = key;
    else if (openDetail === key) openDetail = '';
  }

  function changeReplacement(id: string, value: ChoiceReplacement | undefined) {
    const replacements = {...input.replacements};
    if (value) replacements[id] = value;
    else delete replacements[id];
    onChange({...input, replacements});
  }
</script>

{#snippet entryDisclosure(reference: EntryRef, key: string, label: string)}
  <details name={id + '-detail'} ontoggle={(event) => toggle(key, event.currentTarget.open)}>
    <summary>{label}</summary>
    {#if openDetail === key}<EntryDetails {campaignId} {catalogRevision} {reference} />{/if}
  </details>
{/snippet}

{#snippet featuresAt(level: number, title: string)}
  {@const grants = featureGrants.filter(row => row.levels.includes(level) &&
    !row.grant.benefit.entry?.entryId.startsWith('subclass.')).map(row => row.grant)}
  {@const choices = featureChoices.filter(choice => choice.level === level)}
  {@const subclasses = subclassChoices.filter(choice => choice.level === level)}
  {@const replacements = evaluation?.replacements?.filter(rule => rule.level === level && rule.kind === 'feat') ?? []}
  {#if level > 0 || grants.length || choices.length || subclasses.length || replacements.length}
    <li class="builder-card feature-level">
      <h4>{title}</h4>
      {#if grants.length}
        <span class="campaign-muted">Acquisizioni</span>
        <ul class="builder-detail-list">
          {#each grants as grant, index}
            {@const entry = grant.benefit.entry}
            <li>
              {#if entry}
                {@render entryDisclosure(entry, `${level}/${index}/${referenceKey(entry)}`, name(entry))}
                <span class="campaign-muted">{selectedOptions.has(`${level}/${referenceKey(entry)}`) ? 'Selezionato' : 'Acquisizione automatica'}</span>
              {:else}
                {grant.benefit.description}
                <span class="campaign-muted">Acquisizione automatica</span>
              {/if}
            </li>
          {/each}
        </ul>
      {/if}
      {#if subclasses.length || choices.length}<span class="campaign-muted">Selezioni</span>{/if}
      {#each subclasses as choice (choice.id)}
        {@const classLevel = levels.find(row => row.level === level)?.classLevel ?? 0}
        {@const reached = classRows.find(row => sameEntry(row.class, choice.source))?.level ?? classLevel}
        <ChoiceField {choice} {input} {onChange} {disabled} {pending}>
          {#snippet optionDetail(option)}
            <OptionDescription {campaignId} {catalogRevision} {option} progress={{classLevel: reached, unlock: classLevel}} />
          {/snippet}
        </ChoiceField>
      {/each}
      {#each choices as choice (choice.id)}
        <ChoiceField {choice} {input} {onChange} {disabled} {pending}>
          {#snippet optionDetail(option)}
            <OptionDescription {campaignId} {catalogRevision} {option} />
          {/snippet}
        </ChoiceField>
      {/each}
      {#if replacements.length}<span class="campaign-muted">Sostituzioni consentite</span>{/if}
      {#each replacements as rule (rule.id)}
        <AdvancementReplacements {rule} value={input.replacements?.[rule.id]} {disabled} {pending}
          onChange={(value) => changeReplacement(rule.id, value)} />
      {/each}
      {#if !(grants.length || choices.length || subclasses.length || replacements.length)}
        <p class="campaign-muted">Nessun privilegio aggiuntivo a questo livello.</p>
      {/if}
    </li>
  {/if}
{/snippet}

<div class="builder-sections">
  {#if !levels.length && !featureChoices.some(choice => choice.level === 0)}
    <p class="campaign-muted">Completa la tappa Classe per vedere la progressione convalidata.</p>
  {:else}
    <ol class="feature-timeline" aria-label="Privilegi per livello">
      {@render featuresAt(0, 'Origini')}
      {#each levels as row (row.level)}
        {@render featuresAt(row.level, `Livello ${row.level} · ${name(row.class)}, livello di classe ${row.classLevel}`)}
      {/each}
    </ol>
    {#if classRows.length}
      <section class="builder-card" aria-label="Progressione futura">
        <h4>Progressione futura</h4>
        {#each classRows as row (referenceKey(row.class))}
          {@const key = referenceKey(row.class)}
          <details class="builder-details" name={id + '-detail'} ontoggle={(event) => toggle(key, event.currentTarget.open)}>
            <summary>{name(row.class)}</summary>
            {#if openDetail === key}
              <ProgressionPreview {campaignId} {catalogRevision} reference={row.class} classLevel={row.level} futureOnly />
            {/if}
          </details>
        {/each}
        {#each selectedSubclass as {reference, choice} (choice.id)}
          {@const key = referenceKey(reference)}
          {@const classLevel = classRows.find(row => sameEntry(row.class, choice.source))?.level ?? 0}
          {@const unlock = levels.find(row => row.level === choice.level)?.classLevel}
          <details class="builder-details" name={id + '-detail'} ontoggle={(event) => toggle(key, event.currentTarget.open)}>
            <summary>{name(reference)}</summary>
            {#if openDetail === key}
              <ProgressionPreview {campaignId} {catalogRevision} {reference} {classLevel} {unlock} futureOnly />
            {/if}
          </details>
        {/each}
      </section>
    {/if}
  {/if}
</div>

<style>
  .feature-timeline { display: grid; gap: .75rem; list-style: none; padding: 0; margin: 0; }
  .feature-level { display: grid; gap: .55rem; }
  summary { color: var(--gold); cursor: pointer; }
</style>
