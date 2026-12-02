<script lang="ts">
  import type { ChoiceOption } from '../api';
  import { diagnosticLabel } from '../labels';
  import { withLineage } from '../origin-progression';
  import type { StepProps } from '../step-types';
  import ChoiceCards from './ChoiceCards.svelte';
  import ChoiceField from './ChoiceField.svelte';
  import { choiceBook, sourceLabel, type CardGroup, type ChoiceCard } from './choice-cards';
  import EntryDetails from './EntryDetails.svelte';
  import { lineageDisplayName } from './lineage-names';
  import OptionDescription from './OptionDescription.svelte';

  let {campaignId, catalogRevision, input, evaluation, disabled, pending, onChange}: StepProps = $props();
  const choices = $derived(evaluation?.choices.filter(choice => choice.lineage).map(choice => ({
    ...choice,
    label: choice.label === 'lineage' ? 'Lignaggio' : choice.label,
    options: choice.options.map(option => ({...option, name: lineageDisplayName(option, choice.source)})),
  })) ?? []);
  const empty = 'Nessuna opzione di lignaggio disponibile nei manuali attivi.';

  function lineageCard(option: ChoiceOption): ChoiceCard {
    return {
      id: option.id,
      name: option.name,
      available: option.available && !option.historical,
      historical: option.historical,
      reference: option.entry ?? undefined,
      thumbnailUrl: option.thumbnailUrl,
      source: sourceLabel(option),
      book: choiceBook(option),
      problem: [...new Set(option.issues.map(diagnosticLabel))].join(' · '),
    };
  }

  function choose(card: ChoiceCard, group: CardGroup) {
    update(group.id, [card.id]);
  }

  function update(id: string, selected: string[]) {
    onChange(withLineage(input, id, selected, evaluation?.choices ?? []));
  }
</script>

<div class="builder-sections">
  {#if !choices.length}
    <p class="campaign-muted" role="status">{pending || !evaluation
      ? 'Verifica delle scelte della specie…'
      : 'La specie selezionata non prevede una scelta di lignaggio.'}</p>
  {:else}
    {#each choices as choice (choice.id)}
      {#if choice.min === 1 && choice.max === 1}
        {@const cards = choice.options.map(lineageCard)}
        {@const selected = input.choices[choice.id]?.[0]}
        <ChoiceCards {campaignId} {catalogRevision} {disabled} {pending} illustrated onChoose={choose}
          showGroupLabels={choices.length > 1 || choice.label !== 'Lignaggio'}
          groups={[{id: choice.id, label: choice.label, selected, empty, cards, bySource: 'multiple'}]}>
          {#snippet details(card, _group, readDetails)}
            {#if card.reference}
              <EntryDetails {campaignId} {catalogRevision} reference={card.reference} {readDetails} showMetadata={false} />
            {/if}
          {/snippet}
        </ChoiceCards>
        {#if cards.length && !cards.some(card => card.available) && !pending}
          <p class="campaign-muted" role="status">{empty}</p>
        {:else if selected && cards.length && !cards.some(card => card.id === selected) && !pending}
          <p class="campaign-problem" role="status">La scelta precedente richiede una nuova selezione.</p>
        {/if}
      {:else}
        {#if !choice.options.some(option => option.available) && !pending}
          <p class="campaign-muted" role="status">{empty}</p>
        {/if}
        <ChoiceField {choice} {input} {disabled} {pending} hideUnavailable onChange={build => update(choice.id, build.choices[choice.id] ?? [])}>
          {#snippet optionDetail(option)}
            <OptionDescription {campaignId} {catalogRevision} {option} showMetadata={false} />
          {/snippet}
        </ChoiceField>
      {/if}
    {/each}
  {/if}
</div>
