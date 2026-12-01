<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { CardGroup, ChoiceCard } from './choice-cards';
  import SpeciesThumbnail from './SpeciesThumbnail.svelte';

  let {campaignId, catalogRevision, catalogLoading, catalogUnavailable, groups, disabled, pending = false, side = 'none', illustrated = false, grid = false,
    initialInspector = false, showGroupLabels = true, inspector, onChoose}: {
    campaignId: string;
    catalogRevision?: number;
    catalogLoading?: boolean;
    catalogUnavailable?: boolean;
    groups: CardGroup[];
    disabled: boolean;
    pending?: boolean;
    side?: 'none' | 'left' | 'right';
    illustrated?: boolean;
    grid?: boolean;
    initialInspector?: boolean;
    showGroupLabels?: boolean;
    inspector: Snippet<[ChoiceCard, CardGroup, boolean]>;
    onChoose: (card: ChoiceCard, group: CardGroup) => void;
  } = $props();

  const uid = $props.id();
  let frame = $state<HTMLDivElement>();
  let wide = $state(false);
  const split = $derived(wide && side !== 'none');
  const outsideIndex = $derived(split || (wide && illustrated));
  let inspected = $state<{group: string; card: string} | null>(null);
  const active = $derived.by(() => {
    if (inspected) {
      const group = groups.find(item => item.id === inspected?.group);
      const card = group?.cards.find(item => item.id === inspected?.card);
      if (group && card) return {group, card};
    }
    if (split || initialInspector) {
      for (const group of groups) {
        const card = group.cards.find(item => item.id === group.selected);
        if (card) return {group, card};
      }
    }
    return null;
  });

  $effect(() => {
    if (!frame) return;
    const node = frame;
    function resize() {
      wide = node.clientWidth >= (illustrated ? 35 : 40) * parseFloat(getComputedStyle(document.documentElement).fontSize);
    }
    resize();
    const observer = new ResizeObserver(resize);
    observer.observe(node);
    return () => observer.disconnect();
  });

  function select(card: ChoiceCard, group: CardGroup) {
    if (pending || disabled || !card.available) return;
    inspected = null;
    onChoose(card, group);
  }

  function toggleInspector(card: ChoiceCard, group: CardGroup) {
    inspected = inspected?.card === card.id && inspected.group === group.id
      ? null : {group: group.id, card: card.id};
  }
</script>

{#snippet detail(card: ChoiceCard, group: CardGroup)}
  <div class="choice-inspector" data-choice-inspector id={uid + '-inspector'}>
    {#key `${group.id}/${card.id}/${catalogRevision}`}
      {@render inspector(card, group, inspected?.card === card.id && inspected.group === group.id)}
    {/key}
  </div>
{/snippet}

<div class="choice-layout" class:split class:left={side === 'left'} bind:this={frame}>
  <div class="choice-index">
    {#each groups as group (group.id)}
      <fieldset aria-busy={pending || catalogLoading}>
        <legend class:visually-hidden={!showGroupLabels}>{group.label}</legend>
        {#if group.context}<p class="group-context campaign-muted">{group.context}</p>{/if}
        {#if catalogLoading}<p class="campaign-muted" role="status">Caricamento delle opzioni…</p>
        {:else if !catalogUnavailable && !group.cards.length}<p class="campaign-muted">{group.empty ?? 'Nessuna opzione nei manuali attivi.'}</p>{/if}
        <div class="choice-index-grid" class:illustrated class:grid>
          {#each group.cards as card, index (card.id)}
            {@const selected = group.selected === card.id}
            {@const open = inspected?.card === card.id && inspected.group === group.id}
            {@const activeInline = !outsideIndex && active?.card.id === card.id && active.group.id === group.id}
            {@const cardName = uid + '-' + group.id + '-' + index}
            {@const hasStatus = selected || card.historical || !card.available || Boolean(card.problem)}
            {@const description = [card.source && cardName + '-source', hasStatus && cardName + '-status'].filter(Boolean).join(' ')}
            <div class="choice-card" class:selected class:illustrated>
              <label class="choice-label" class:unavailable={!card.available || disabled}>
                {#if illustrated && card.reference}
                  <SpeciesThumbnail {campaignId} {catalogRevision} reference={card.reference} src={card.thumbnailUrl} />
                {/if}
                <span class="choice-copy">
                  <input type="radio" name={uid + '-' + group.id} checked={selected} aria-labelledby={cardName}
                    aria-describedby={description || undefined}
                    aria-disabled={pending || undefined} disabled={disabled || !card.available}
                    onclick={(event) => { if (pending) event.preventDefault(); }}
                    onkeydown={(event) => {
                      if (pending && [' ', 'ArrowDown', 'ArrowUp', 'ArrowRight', 'ArrowLeft'].includes(event.key)) event.preventDefault();
                    }}
                    onchange={() => select(card, group)} />
                  <span class="choice-name" id={cardName}>{card.name}</span>
                  {#if card.source}
                    <span class="choice-source campaign-muted" id={cardName + '-source'}>{card.source}</span>
                  {/if}
                </span>
              </label>
              {#if hasStatus}
                <small class="choice-status" id={cardName + '-status'}>
                  {#if selected}<span class="choice-check" aria-hidden="true">✓</span>Selezione attuale{/if}
                  {#if card.historical}{selected ? ' · ' : ''}Versione storica
                  {:else if !card.available}{selected ? ' · ' : ''}Indisponibile{/if}
                  {#if card.problem}<span class="choice-unavailable">{card.problem}</span>{/if}
                </small>
              {/if}
              {#if card.reference}
                <button type="button" class="choice-detail-toggle"
                  aria-label={open ? `Chiudi dettagli di ${card.name}` : `Dettagli di ${card.name}`}
                  aria-controls={open ? uid + '-inspector' : undefined} aria-expanded={open}
                  onclick={() => toggleInspector(card, group)}>
                  {open ? 'Chiudi' : 'Dettagli'}
                </button>
              {/if}
            </div>
            {#if activeInline}{@render detail(card, group)}{/if}
          {/each}
        </div>
      </fieldset>
    {/each}
  </div>
  {#if outsideIndex && active}{@render detail(active.card, active.group)}{/if}
</div>

<style>
  .choice-layout, .choice-index, .choice-index-grid {
    display: grid;
    align-content: start;
    gap: .75rem;
    min-width: 0;
  }
  .choice-layout.split {
    grid-template-columns: minmax(0, 1.1fr) minmax(0, 1fr);
    align-items: start;
    column-gap: clamp(.85rem, 3vw, 1.5rem);
  }
  .choice-layout.split.left { grid-template-columns: minmax(0, 1fr) minmax(0, 1.1fr); }
  .choice-layout.split.left > .choice-index { grid-column: 2; grid-row: 1; }
  .choice-layout.split.left > .choice-inspector { grid-column: 1; grid-row: 1; }
  .choice-index-grid.illustrated { grid-template-columns: repeat(auto-fit, minmax(min(100%, 12rem), 1fr)); }
  .choice-index-grid.grid { grid-template-columns: repeat(auto-fit, minmax(min(100%, 9.5rem), 1fr)); }
  .choice-index-grid > .choice-inspector { grid-column: 1 / -1; }
  fieldset { display: grid; min-width: 0; gap: .5rem; border: 0; margin: 0; padding: 0; }
  legend { margin-block-end: .4rem; font-weight: 650; }
  .visually-hidden { position: absolute; width: 1px; height: 1px; padding: 0; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
  .group-context, fieldset > p { margin: 0; }
  .choice-card {
    display: grid;
    align-content: space-between;
    grid-template-columns: minmax(0, 1fr) auto;
    min-width: 0;
    border: 1px solid var(--border);
    border-radius: .55rem;
    background: var(--surface);
    overflow-wrap: anywhere;
  }
  .choice-card.selected {
    border-color: var(--gold);
    background: color-mix(in srgb, var(--gold) 9%, var(--surface));
  }
  .choice-card:has(input:focus-visible) {
    outline: 2px solid var(--focus, var(--gold));
    outline-offset: 2px;
  }
  .choice-label {
    grid-column: 1 / -1;
    display: grid;
    min-width: 0;
    min-height: 44px;
    cursor: pointer;
  }
  .choice-label.unavailable { cursor: default; }
  .choice-copy {
    min-width: 0;
    min-height: 44px;
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    align-content: center;
    align-items: center;
    gap: .1rem .5rem;
    padding: .6rem .75rem .1rem;
  }
  .choice-card:not(:has(.choice-status, .choice-detail-toggle)) .choice-copy { padding-block-end: .6rem; }
  .choice-name { font: 1.35rem/1.1 var(--heading); }
  .choice-source { grid-column: 2; font-size: .79rem; }
  input { width: 1.15rem; height: 1.15rem; margin: 0; accent-color: var(--gold); }
  .choice-status { grid-column: 1; color: var(--muted); line-height: 1.3; align-self: center; padding: .25rem .25rem .25rem .75rem; }
  .choice-check { margin-inline-end: .25em; }
  .choice-unavailable { display: block; }
  .selected .choice-status { color: var(--gold); }
  .choice-detail-toggle {
    grid-column: 2;
    border: 0;
    min-width: 44px;
    min-height: 44px;
    padding: .35rem .7rem;
    margin-inline-end: .1rem;
    color: var(--gold);
    background: transparent;
    font-size: .83rem;
  }
  .choice-inspector { min-width: 0; }
  @media (max-width: 31rem) {
    .choice-index-grid:is(.illustrated, .grid) { grid-template-columns: minmax(0, 1fr); }
    .choice-card.illustrated { grid-template-columns: 4.75rem minmax(0, 1fr) auto; }
    .choice-card.illustrated .choice-label { display: contents; }
    .choice-card.illustrated .choice-copy { grid-column: 2 / -1; }
    .choice-card.illustrated .choice-status { grid-column: 2; }
    .choice-card.illustrated .choice-detail-toggle { grid-column: 3; }
  }
  @media (max-width: 21rem) {
    .choice-card:not(.illustrated) { grid-template-columns: minmax(0, 1fr); }
    .choice-card:not(.illustrated) .choice-detail-toggle { grid-column: 1; justify-self: start; }
    .choice-card.illustrated { grid-template-columns: 3.25rem minmax(0, 1fr); }
    .choice-card.illustrated .choice-detail-toggle { grid-column: 2; justify-self: start; }
  }
</style>
