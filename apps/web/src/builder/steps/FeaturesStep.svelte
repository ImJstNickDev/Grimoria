<script lang="ts">
  import { legacyLanguageRuleLabel } from '../../catalog/legacy-labels';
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
    (choice.subclass ?? choice.options.some(option => option.entry?.entryId.startsWith('subclass.')))) ?? []);
  const featureChoices = $derived(evaluation?.choices.filter(choice => choice.step === 'features') ?? []);
  const selectedOptions = $derived(new Set((evaluation?.choices ?? []).flatMap(choice => choice.options
    .filter(option => (evaluation?.retainedChoices[choice.id] ?? []).includes(option.id))
    .flatMap(option => [option.entry, ...(option.benefits ?? []).map(benefit => benefit.entry)]
      .flatMap(entry => entry ? [`${choice.level}/${referenceKey(entry)}`] : [])))));
  const selectedSubclass = $derived(subclassChoices.flatMap(choice => choice.options
    .filter(option => option.entry && (evaluation?.retainedChoices[choice.id] ?? []).includes(option.id))
    .flatMap(option => option.entry ? [{reference: option.entry, choice, label: option.name}] : [])));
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
  let futureOpen = $state(false);
  let inspected = $state<{choiceId: string; optionId: string; entryKey: string}>();

  function isFightingStyle(choiceId: string) {
    return /(?:^|\/)fighting-style(?:-\d+)?$/.test(choiceId);
  }
  $effect(() => {
    if (!inspected) return;
    const choice = featureChoices.find(choice => choice.id === inspected?.choiceId);
    const option = choice?.options.find(option => option.id === inspected?.optionId);
    if (!option?.entry || referenceKey(option.entry) !== inspected.entryKey) inspected = undefined;
  });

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
    !row.grant.benefit.entry?.entryId.startsWith('subclass.') &&
    (!row.grant.benefit.entry || !selectedOptions.has(`${level}/${referenceKey(row.grant.benefit.entry)}`))).map(row => row.grant)}
  {@const choices = featureChoices.filter(choice => choice.level === level)}
  {@const subclasses = selectedSubclass.filter(({choice}) => choice.level === level)}
  {@const replacements = evaluation?.replacements?.filter(rule => rule.level === level && rule.kind === 'feat') ?? []}
  {#if grants.length || choices.length || subclasses.length || replacements.length}
    <li class="feature-level">
      <h4>{title}</h4>
      {#each subclasses as {reference, label, choice} (choice.id)}
        {@render entryDisclosure(reference, `subclass/${choice.id}/${referenceKey(reference)}`, `Sottoclasse · ${label}`)}
      {/each}
      {#each choices as choice (choice.id)}
        {#if isFightingStyle(choice.id)}
          {@const active = inspected?.choiceId === choice.id ? choice.options.find(option =>
            option.id === inspected?.optionId && option.entry && referenceKey(option.entry) === inspected?.entryKey) : undefined}
          {@const inspectorId = `${id}-${choice.id}-inspector`}
          <div class="style-inspection" class:inspecting={Boolean(active?.entry)}>
            <ChoiceField {choice} {input} {onChange} {disabled} {pending} cards>
              {#snippet optionDetail(option)}
                {#if option.entry}
                  {@const entryKey = referenceKey(option.entry)}
                  <button type="button" class="shell-button inspect-style" aria-label={`Dettagli di ${option.name}`}
                    aria-expanded={active?.id === option.id} aria-controls={inspectorId}
                    onclick={() => inspected = active?.id === option.id ? undefined : {choiceId: choice.id, optionId: option.id, entryKey}}>Dettagli</button>
                {/if}
              {/snippet}
            </ChoiceField>
            <div class="style-detail" id={inspectorId} hidden={!active?.entry}>
              {#if active?.entry}
                {#key referenceKey(active.entry)}
                  <EntryDetails {campaignId} {catalogRevision} reference={active.entry} label={`Scheda di ${active.name}`} preview />
                {/key}
              {/if}
            </div>
          </div>
        {:else}
          <ChoiceField {choice} {input} {onChange} {disabled} {pending}>
            {#snippet optionDetail(option)}
              <OptionDescription {campaignId} {catalogRevision} {option} />
            {/snippet}
          </ChoiceField>
        {/if}
      {/each}
      {#if replacements.length}<span class="campaign-muted">Sostituzioni consentite</span>{/if}
      {#each replacements as rule (rule.id)}
        <AdvancementReplacements {rule} value={input.replacements?.[rule.id]} {disabled} {pending}
          onChange={(value) => changeReplacement(rule.id, value)} />
      {/each}
      {#if grants.length}
        <details class="automatic-grants">
          <summary>Acquisizioni automatiche · {grants.length}</summary>
          <ul class="builder-detail-list">
            {#each grants as grant, index}
              {@const entry = grant.benefit.entry}
              <li>
                {#if entry}
                  {@render entryDisclosure(entry, `${level}/${index}/${referenceKey(entry)}`, name(entry))}
                {:else}
                  {legacyLanguageRuleLabel(grant.benefit.description ?? '')}
                {/if}
              </li>
            {/each}
          </ul>
        </details>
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
      <details class="future" ontoggle={(event) => {
        futureOpen = event.currentTarget.open;
        if (!futureOpen && openDetail.startsWith('future/')) openDetail = '';
      }}>
        <summary>Progressione futura</summary>
        {#if futureOpen}
          {#each classRows as row (referenceKey(row.class))}
            {@const key = 'future/' + referenceKey(row.class)}
            <details class="builder-details" name={id + '-detail'} ontoggle={(event) => toggle(key, event.currentTarget.open)}>
              <summary>{name(row.class)}</summary>
              {#if openDetail === key}
                <ProgressionPreview {campaignId} {catalogRevision} reference={row.class} classLevel={row.level} futureOnly />
              {/if}
            </details>
          {/each}
          {#each selectedSubclass as {reference, choice, label} (choice.id)}
            {@const key = 'future/' + referenceKey(reference)}
            {@const classLevel = classRows.find(row => sameEntry(row.class, choice.source))?.level ?? 0}
            {@const unlock = levels.find(row => row.level === choice.level)?.classLevel}
            <details class="builder-details" name={id + '-detail'} ontoggle={(event) => toggle(key, event.currentTarget.open)}>
              <summary>{label}</summary>
              {#if openDetail === key}
                <ProgressionPreview {campaignId} {catalogRevision} {reference} {classLevel} {unlock} futureOnly />
              {/if}
            </details>
          {/each}
        {/if}
      </details>
    {/if}
  {/if}
</div>

<style>
  .feature-timeline { display: grid; gap: .75rem; list-style: none; padding: 0; margin: 0; }
  .feature-level { display: grid; gap: .4rem; border-block-end: 1px solid var(--border); padding-block-end: .6rem; }
  .feature-level h4 { margin: 0; }
  .automatic-grants { padding-block: .2rem; }
  .feature-level .builder-detail-list { margin: .25rem 0 0; }
  .feature-level .builder-detail-list > li { padding-block: .2rem; }
  .style-inspection { display: grid; min-width: 0; }
  .style-detail { min-width: 0; padding: .65rem; border: 1px solid var(--border); border-radius: .45rem; }
  .inspect-style { min-height: 2.75rem; padding: .2rem .45rem; }
  .inspect-style[aria-expanded='true'] { color: var(--gold); background: var(--raised); }
  .future { border: 1px solid var(--border); border-radius: .45rem; padding: .65rem; }
  .future > details { margin-block-start: .45rem; }
  @media (min-width: 960px) {
    .inspecting { grid-template-columns: minmax(0, 3fr) minmax(0, 2fr); align-items: start; gap: .7rem; }
  }
  summary { color: var(--gold); cursor: pointer; }
</style>
