<script lang="ts">
  import { catalogName } from '../api';
  import type { ChoiceOption, ChoiceView } from '../api';
  import type { StepProps } from '../step-types';
  import ChoiceField from './ChoiceField.svelte';
  import EntryDetails from './EntryDetails.svelte';
  import OptionDescription from './OptionDescription.svelte';

  let {campaignId, catalogRevision, input, options, disabled, pending, onChange, choices}: Omit<StepProps, 'evaluation'> & {choices: ChoiceView[]} = $props();
  let inspected = $state<string>();
  const roots = $derived(choices.filter(choice => !choices.some(parent => parent.id === choice.parentChoiceId)));

  function childChoices(parent: ChoiceView, optionId: string) {
    return choices.filter(choice => choice.parentChoiceId === parent.id && choice.parentOptionId === optionId);
  }
</script>

{#snippet branch(choice: ChoiceView)}
  {#snippet optionDetail(option: ChoiceOption)}
    {#if option.benefits?.length}
      <ul class="branch-benefits">
        {#each option.benefits as benefit}
          {#if benefit.entry}
            {@const name = benefit.name ?? catalogName(benefit.entry, options)}
            <li>{benefit.quantity == null ? name : `${benefit.quantity} × ${name}`}</li>
          {:else if benefit.description}
            <li>{benefit.description}</li>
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
    {#if option.entry && !choice.equipment && choice.step !== 'equipment'}
      <OptionDescription {campaignId} {catalogRevision} {option} />
    {/if}
  {/snippet}
  {#if choice.min === 0}<p class="optional-choice campaign-muted">Scelta facoltativa</p>{/if}
  <ChoiceField {choice} {input} {onChange} {disabled} {pending} {optionDetail} />
  {#each new Set(input.choices[choice.id] ?? []) as optionId (optionId)}
    {#each childChoices(choice, optionId) as child (child.id)}
      <div class="branch-component">
        {@render branch(child)}
      </div>
    {/each}
  {/each}
{/snippet}

<div class="choice-tree">
  {#each roots as choice (choice.id)}
    {@const sourceName = catalogName(choice.source, options)}
    <section class="builder-card choice-branch" class:kit-choice={choice.equipment || choice.step === 'equipment'}>
      <header>
        <h3>{sourceName}</h3>
        <div class="campaign-actions">
          <button type="button" aria-expanded={inspected === choice.id}
            aria-label={`Dettagli di ${sourceName}`}
            onclick={() => inspected = inspected === choice.id ? undefined : choice.id}>Dettagli della fonte</button>
        </div>
      </header>
      {#if inspected === choice.id}
        <EntryDetails {campaignId} {catalogRevision} reference={choice.source} label={`Scheda di ${sourceName}`} />
      {/if}
      {@render branch(choice)}
    </section>
  {/each}
</div>

<style>
  .choice-tree, .choice-branch { display: grid; gap: .9rem; }
  header { display: flex; align-items: center; justify-content: space-between; gap: .7rem; flex-wrap: wrap; }
  h3 { margin: 0; overflow-wrap: anywhere; }
  .optional-choice { margin: 0; font-size: .9rem; }
  .branch-benefits { padding: .2rem 0 0 1.15rem; margin: 0; font-size: .9rem; display: grid; gap: .25rem; }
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
