<script lang="ts">
  import { catalogName } from '../api';
  import { diagnosticLabel } from '../labels';
  import { sameEntry } from '../origin-progression';
  import type { StepProps } from '../step-types';
  import ChoiceCards from './ChoiceCards.svelte';
  import { choiceBook, sourceLabel, type CardGroup, type ChoiceCard } from './choice-cards';
  import ProgressionPreview from './ProgressionPreview.svelte';

  let {campaignId, catalogRevision, input, evaluation, options, disabled, pending, targetLevel, onChange}: StepProps & {
    targetLevel: number;
  } = $props();
  const choices = $derived(evaluation?.choices.filter(choice => choice.subclass) ?? []);
  const groups: CardGroup[] = $derived(choices.map(choice => ({
      id: choice.id, label: catalogName(choice.source, options),
      selected: input.choices[choice.id]?.[0],
      empty: 'Nessuna opzione accessibile.',
      bySource: true,
      cards: choice.options.map(option => ({
        id: option.id,
        name: option.name,
        reference: option.entry ?? undefined,
        source: sourceLabel(option),
        book: choiceBook(option),
        preview: [...new Set(option.benefits.flatMap(benefit => benefit.name ? [benefit.name] : []))].slice(0, 3).join(' · '),
        available: option.available && !option.historical,
        historical: option.historical,
        problem: [...new Set(option.issues.map(diagnosticLabel))].join(' · '),
      })),
  })));

  function choose(card: ChoiceCard, group: CardGroup) {
    onChange({...input, choices: {...input.choices, [group.id]: [card.id]}});
  }
</script>

<div class="builder-sections">
  {#if !groups.length}
    <p class="campaign-muted" role="status">{pending ? 'Verifica dello sblocco della sottoclasse…' : 'Completa i livelli nella tappa Classe.'}</p>
  {:else}
    <ChoiceCards {campaignId} {catalogRevision} {groups} {disabled} {pending} previewLinks onChoose={choose}>
      {#snippet details(card, group, readDetails)}
        {@const choice = choices.find(item => item.id === group.id)!}
        {@const classLevel = evaluation?.classLevels.find(item => sameEntry(item.class, choice.source))?.level ?? 0}
        {@const unlock = evaluation?.levels.find(level => level.level === choice.level)?.classLevel}
        <p class="campaign-muted">{classLevel ? `Livello di classe ${classLevel} · ` : ''}Personaggio di livello {targetLevel}</p>
        {#if unlock}<p>Sottoclasse al livello di classe {unlock}.</p>{/if}
        {#if card.reference}
          <ProgressionPreview {campaignId} {catalogRevision} reference={card.reference} {classLevel} {unlock} {readDetails} showMetadata={false} />
        {/if}
      {/snippet}
    </ChoiceCards>
    {#each groups as group (group.id)}
      {#if group.selected && !group.cards.some(card => card.id === group.selected) && group.cards.length > 0 && !pending}
        <p class="campaign-problem" role="status">Scegli una nuova sottoclasse per {group.label}.</p>
      {/if}
    {/each}
  {/if}
</div>
