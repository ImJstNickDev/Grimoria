<script lang="ts">
  import { catalogName, referenceKey } from '../api';
  import { diagnosticLabel } from '../labels';
  import { sameEntry } from '../origin-progression';
  import type { StepProps } from '../step-types';
  import ChoiceCards from './ChoiceCards.svelte';
  import type { CardGroup, ChoiceCard } from './choice-cards';
  import ProgressionPreview from './ProgressionPreview.svelte';

  let {campaignId, catalogRevision, input, evaluation, options, disabled, pending, targetLevel, onChange}: StepProps & {
    targetLevel: number;
  } = $props();
  const choices = $derived(evaluation?.choices.filter(choice => choice.subclass) ?? []);
  const groups = $derived(choices.map(choice => {
    const level = evaluation?.classLevels.find(item => sameEntry(item.class, choice.source))?.level;
    return {
      id: choice.id, label: catalogName(choice.source, options),
      context: level ? `Livello di classe ${level} · Personaggio di livello ${targetLevel}` : undefined,
      selected: input.choices[choice.id]?.[0],
      empty: 'Nessuna sottoclasse disponibile. Verifica i manuali con il Dungeon Master o torna alla tappa Classe.',
      cards: choice.options.map(option => ({
        id: option.id,
        name: option.name,
        reference: option.entry ?? undefined,
        source: [option.sourceName, option.edition === 'system' ? undefined : option.edition].filter(Boolean).join(' · '),
        available: option.available && !option.historical,
        historical: option.historical,
        problem: [...new Set(option.issues.map(diagnosticLabel))].join(' · '),
      })),
    };
  }));

  function choose(card: ChoiceCard, group: CardGroup) {
    onChange({...input, choices: {...input.choices, [group.id]: [card.id]}});
  }
</script>

<div class="builder-sections">
  {#if !groups.length}
    <p class="campaign-muted" role="status">{pending ? 'Verifica dello sblocco della sottoclasse…' : 'Completa i livelli nella tappa Classe.'}</p>
  {:else}
    <ChoiceCards {campaignId} {catalogRevision} {groups} {disabled} {pending} side="right" onChoose={choose}>
      {#snippet inspector(card, group, expanded)}
        {@const choice = choices.find(item => item.id === group.id)!}
        {@const classLevel = evaluation?.classLevels.find(item => sameEntry(item.class, choice.source))?.level ?? 0}
        {@const unlock = evaluation?.levels.find(level => level.level === choice.level)?.classLevel}
        <section class="builder-card" aria-label={'Dati della sottoclasse ' + card.name}>
          <h3 class="builder-section-title">{card.name}</h3>
          {#if classLevel}<p class="campaign-muted">Livello di classe {classLevel} · Personaggio di livello {targetLevel}</p>{/if}
          {#if unlock}<p>Sblocco al livello di classe {unlock}</p>{/if}
          {#if expanded && card.reference}
            {#key referenceKey(card.reference)}
              <ProgressionPreview {campaignId} {catalogRevision} reference={card.reference} {classLevel} {unlock} showMetadata={false} />
            {/key}
          {/if}
        </section>
      {/snippet}
    </ChoiceCards>
    {#each groups as group (group.id)}
      {#if group.selected && !group.cards.some(card => card.id === group.selected) && group.cards.length > 0 && !pending}
        <p class="campaign-problem" role="status">Scegli una nuova sottoclasse per {group.label}.</p>
      {/if}
    {/each}
  {/if}
</div>
