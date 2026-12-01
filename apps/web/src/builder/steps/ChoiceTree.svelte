<script lang="ts">
  import { untrack } from 'svelte';
  import { catalogName, referenceKey } from '../api';
  import type { ChoiceOption, ChoiceView, EntryRef } from '../api';
  import { legacyLanguageRuleLabel } from '../../catalog/legacy-labels';
  import BuilderDetails from '../overlays/BuilderDetails.svelte';
  import type { StepProps } from '../step-types';
  import ChoiceField from './ChoiceField.svelte';
  import EntryDetails from './EntryDetails.svelte';
  import OptionDescription from './OptionDescription.svelte';
  import WeaponMasteryDetails from './WeaponMasteryDetails.svelte';
  import { createChoiceEntryReader } from './choice-entry-reader';
  import { masteryBenefit } from './weapon-choice';

  let {campaignId, catalogRevision, input, options, disabled, pending, onChange, choices, groupBySource = false, dialogDetails = false}:
    Omit<StepProps, 'evaluation'> & {choices: ChoiceView[]; groupBySource?: boolean; dialogDetails?: boolean} = $props();
  let inspected = $state<string>();
  const roots = $derived(choices.filter(choice => !choices.some(parent => parent.id === choice.parentChoiceId)));
  const authorization = $derived.by(() => dialogDetails ? `${campaignId}/${catalogRevision}` : undefined);
  const reader = $derived.by(() => authorization !== undefined
    ? createChoiceEntryReader(untrack(() => campaignId))
    : undefined);
  $effect(() => {
    const currentReader = reader;
    return () => currentReader?.dispose();
  });

  const groups = $derived.by(() => {
    const groups = new Map<string, {source: EntryRef; choices: ChoiceView[]}>();
    for (const choice of roots) {
      const key = groupBySource ? referenceKey(choice.source) : choice.id;
      const group = groups.get(key);
      if (group) group.choices.push(choice);
      else groups.set(key, {source: choice.source, choices: [choice]});
    }
    return [...groups].map(([key, group]) => ({key, ...group}));
  });

  function childChoices(parent: ChoiceView, optionId: string) {
    return choices.filter(choice => choice.parentChoiceId === parent.id && choice.parentOptionId === optionId);
  }

  function isFeyStep(choice: ChoiceView) {
    return [choice.id, choice.source.entryId].some(id => /(?:^|[./-])fey-step(?:$|[./-])/.test(id));
  }
</script>

{#snippet branch(choice: ChoiceView)}
  {@const feyStep = dialogDetails && isFeyStep(choice)}
  {@const weaponChoices = dialogDetails && choice.options.some(masteryBenefit)}
  {#snippet optionDetail(option: ChoiceOption, previewId: string)}
    {@const mastery = weaponChoices ? masteryBenefit(option) : undefined}
    {@const ruleText = feyStep ? (option.benefits ?? []).flatMap(benefit =>
      benefit.kind === 'rule' && benefit.description ? [benefit.description] : []).join('\n\n') : undefined}
    {@const benefits = (option.benefits ?? []).filter(benefit =>
      benefit !== mastery && (!feyStep || benefit.kind !== 'rule')).filter(benefit => !groupBySource || benefit.kind !== 'entry'
      || !benefit.entry || !option.entry || referenceKey(benefit.entry) !== referenceKey(option.entry)
      || (benefit.quantity != null && benefit.quantity !== 1))}
    {#if benefits.length}
      <ul class="branch-benefits">
        {#each benefits as benefit}
          {#if benefit.kind === 'weaponMastery' && benefit.mastery}
            <li>{benefit.name ?? catalogName(benefit.mastery, options)}</li>
          {:else if benefit.entry}
            {@const name = benefit.name ?? catalogName(benefit.entry, options)}
            <li>{benefit.quantity == null ? name : `${benefit.quantity} × ${name}`}</li>
          {:else if benefit.description}
            <li>{benefit.kind === 'rule' ? legacyLanguageRuleLabel(benefit.description) : benefit.description}</li>
          {/if}
        {/each}
      </ul>
    {/if}
    {#if option.pendingChoices?.length && (!(input.choices[choice.id] ?? []).includes(option.id) || !childChoices(choice, option.id).length)}
      <ul class="branch-benefits campaign-muted">
        {#each option.pendingChoices as component}
          <li>{component.label} · {component.min === component.max ? component.max : `${component.min}–${component.max}`} da scegliere</li>
        {/each}
      </ul>
    {/if}
    {#if mastery && reader}
      {#key reader}
        <WeaponMasteryDetails {campaignId} {reader} {previewId} weapon={mastery.entry} mastery={mastery.mastery}
          title={option.name} masteryName={mastery.name ?? catalogName(mastery.mastery, options)} />
      {/key}
    {:else if !choice.equipment && choice.step !== 'equipment'}
      {#key reader}
        <OptionDescription {campaignId} {catalogRevision} {option} compact={groupBySource} dialog={dialogDetails}
          description={ruleText} {previewId} previewReader={reader} />
      {/key}
    {/if}
  {/snippet}
  {#if choice.min === 0}<p class="optional-choice campaign-muted">Scelta facoltativa</p>{/if}
  <ChoiceField {choice} {input} {onChange} {disabled} {pending} {optionDetail} cards={groupBySource}
    hideUnavailable={weaponChoices}
    optionHasPreview={dialogDetails ? option => Boolean(option.entry || masteryBenefit(option)) : undefined}
    tiles={feyStep || weaponChoices ? 'selection' : undefined}>
    {#snippet optionNote(option)}
      {@const mastery = weaponChoices ? masteryBenefit(option) : undefined}
      {#if mastery}<span class="mastery-note campaign-muted">{mastery.name ?? catalogName(mastery.mastery, options)}</span>{/if}
    {/snippet}
  </ChoiceField>
  {#each new Set(input.choices[choice.id] ?? []) as optionId (optionId)}
    {#each childChoices(choice, optionId) as child (child.id)}
      <div class="branch-component">
        {@render branch(child)}
      </div>
    {/each}
  {/each}
{/snippet}

<div class="choice-tree">
  {#each groups as {key, source, choices: groupChoices} (key)}
    {@const sourceName = groupChoices[0]?.sourceName ?? catalogName(source, options)}
    <section class="builder-card choice-branch" class:kit-choice={!groupBySource && groupChoices.some(choice => choice.equipment || choice.step === 'equipment')}>
      <header>
        <h3>{sourceName}</h3>
        <div class="campaign-actions">
          {#if dialogDetails}
            {@const feyStep = groupChoices.some(isFeyStep)}
            <BuilderDetails title={sourceName} label={feyStep ? 'Descrizione' : 'Dettagli della fonte'}
              accessibleLabel={`${feyStep ? 'Descrizione' : 'Dettagli'} di ${sourceName}`}>
              <EntryDetails {campaignId} {catalogRevision} reference={source} showMetadata={false} />
            </BuilderDetails>
          {:else}
            <button type="button" aria-expanded={inspected === key}
              aria-label={`Dettagli di ${sourceName}`}
              onclick={() => inspected = inspected === key ? undefined : key}>Dettagli della fonte</button>
          {/if}
        </div>
      </header>
      {#if inspected === key}
        <EntryDetails {campaignId} {catalogRevision} reference={source} label={`Scheda di ${sourceName}`} />
      {/if}
      {#each groupChoices as choice (choice.id)}
        {@render branch(choice)}
      {/each}
    </section>
  {/each}
</div>

<style>
  .choice-tree, .choice-branch { display: grid; gap: .9rem; }
  header { display: flex; align-items: center; justify-content: space-between; gap: .7rem; flex-wrap: wrap; }
  h3 { margin: 0; overflow-wrap: anywhere; }
  .optional-choice { margin: 0; font-size: .9rem; }
  .branch-benefits { padding: .2rem 0 0 1.15rem; margin: 0; font-size: .9rem; display: grid; gap: .25rem; }
  .mastery-note { grid-column: 2; font-size: .88rem; font-weight: 400; }
  .kit-choice > :global(.step-choices) {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 12rem), 1fr));
    align-items: start;
    gap: .5rem;
  }
  .kit-choice > :global(.step-choices) > :global(:not(.step-option)) { grid-column: 1 / -1; }
  .kit-choice > :global(.step-choices) > :global(.step-option) {
    border: 1px solid var(--border);
    border-radius: .45rem;
    padding: .35rem .65rem .65rem;
  }
  .kit-choice > :global(.step-choices) > :global(.step-option:has(input:checked)) {
    border-color: color-mix(in srgb, var(--gold) 66%, var(--border));
  }
  .branch-component { padding-inline-start: .8rem; border-inline-start: 2px solid var(--border, #ffffff24); }
</style>
