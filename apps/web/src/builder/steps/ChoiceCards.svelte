<script lang="ts">
  import { untrack, type Snippet } from 'svelte';
  import { SvelteMap } from 'svelte/reactivity';
  import type { CatalogDetail } from '../../catalog/api';
  import { referenceKey, type EntryRef } from '../api';
  import BuilderDetails from '../overlays/BuilderDetails.svelte';
  import { bookGroups, type CardGroup, type ChoiceCard } from './choice-cards';
  import { createChoiceEntryReader, type ChoiceEntryReader } from './choice-entry-reader';
  import SpeciesThumbnail from './SpeciesThumbnail.svelte';

  let {campaignId, catalogRevision, catalogLoading, catalogUnavailable, groups, disabled, pending = false, illustrated = false,
    showGroupLabels = true, previewLinks = false, summarize, details, onChoose}: {
    campaignId: string;
    catalogRevision?: number;
    catalogLoading?: boolean;
    catalogUnavailable?: boolean;
    groups: CardGroup[];
    disabled: boolean;
    pending?: boolean;
    illustrated?: boolean;
    showGroupLabels?: boolean;
    previewLinks?: boolean;
    summarize?: (entry: CatalogDetail) => string | undefined;
    details: Snippet<[ChoiceCard, CardGroup, ChoiceEntryReader['read']]>;
    onChoose: (card: ChoiceCard, group: CardGroup) => void;
  } = $props();
  const uid = $props.id();
  const authorization = $derived.by(() => `${campaignId}/${catalogRevision}`);
  const reads = $derived.by(() => {
    void authorization;
    return {reader: createChoiceEntryReader(untrack(() => campaignId)), previews: new SvelteMap<string, CatalogDetail | null>()};
  });
  $effect(() => {
    const {reader} = reads;
    return () => reader.dispose();
  });

  function readDetails(reference: EntryRef & {releaseId?: string}, includeLinks: boolean) {
    const {reader, previews} = reads;
    const key = referenceKey(reference);
    return reader.read(reference, includeLinks || previewLinks).then(detail => {
      previews.set(key, detail);
      return detail;
    }).catch(error => {
      previews.set(key, null);
      throw error;
    });
  }

  function loadPreview(card: ChoiceCard) {
    if (!card.reference || card.preview || reads.previews.has(referenceKey(card.reference))) return;
    void readDetails(card.reference, previewLinks).catch(() => undefined);
  }

  function previewText(card: ChoiceCard) {
    if (!card.reference || card.preview) return card.preview;
    const detail = reads.previews.get(referenceKey(card.reference));
    if (detail === undefined) return 'Caricamento anteprima…';
    if (!detail) return 'Anteprima non disponibile.';
    const text = summarize?.(detail) || detail.description.replace(/\s+/gu, ' ').trim();
    if (text.length <= 160) return text;
    const excerpt = text.slice(0, 160);
    const wordEnd = excerpt.lastIndexOf(' ');
    return `${wordEnd > 0 ? excerpt.slice(0, wordEnd) : excerpt}…`;
  }

  function select(card: ChoiceCard, group: CardGroup) {
    if (!pending && !disabled && card.available) onChoose(card, group);
  }
</script>

<div class="choice-index">
  {#each groups as group (group.id)}
    <fieldset aria-busy={pending || catalogLoading}>
      <legend class:visually-hidden={!showGroupLabels}>{group.label}</legend>
      {#if catalogLoading}<p class="campaign-muted" role="status">Caricamento delle opzioni…</p>
      {:else if !catalogUnavailable && !group.cards.length}<p class="campaign-muted">{group.empty ?? 'Nessuna opzione nei manuali attivi.'}</p>{/if}
      {#each bookGroups(group) as section, sectionIndex (section.id)}
        {@const headingId = section.label ? uid + '-' + group.id + '-source-' + sectionIndex : undefined}
        <div class="choice-source-group">
          {#if section.label}<h3 class="choice-source-heading" id={headingId}>{section.label}</h3>{/if}
          <div class="choice-index-grid" class:illustrated>
            {#each section.cards as card, index (card.id)}
              {@const selected = group.selected === card.id}
              {@const cardName = uid + '-' + group.id + '-' + sectionIndex + '-' + index}
              {@const preview = previewText(card)}
              {@const previewId = cardName + '-preview'}
              {@const hasStatus = selected || card.historical || !card.available || Boolean(card.problem)}
              {@const description = [card.reference && preview && previewId, headingId, card.source && !section.book && cardName + '-source',
                hasStatus && cardName + '-status'].filter(Boolean).join(' ')}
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
                    {#if card.source && !section.book}
                      <span class="choice-source campaign-muted" id={cardName + '-source'}>{card.source}</span>
                    {/if}
                  </span>
                </label>
                {#if hasStatus}
                  <small class="choice-status" id={cardName + '-status'}>
                    {#if selected}Selezione attuale{/if}
                    {#if card.historical}{selected ? ' · ' : ''}Versione storica
                    {:else if !card.available}{selected ? ' · ' : ''}Indisponibile{/if}
                    {#if card.problem}<span class="choice-unavailable">{card.problem}</span>{/if}
                  </small>
                {/if}
                {#if card.reference}
                  <div class="choice-detail">
                    <BuilderDetails title={card.name} subtitle={card.source} {preview} {previewId} previewDelay={220}
                      anchor={(opener) => opener.closest<HTMLElement>('.choice-card')} onPreview={() => loadPreview(card)}
                      accessibleLabel={`Dettagli di ${card.name}`} label="Dettagli">
                      {@render details(card, group, readDetails)}
                    </BuilderDetails>
                  </div>
                {/if}
              </div>
            {/each}
          </div>
        </div>
      {/each}
    </fieldset>
  {/each}
</div>

<style>
  .choice-index, .choice-source-group, .choice-index-grid {
    display: grid;
    align-content: start;
    gap: .75rem;
    min-width: 0;
  }
  .choice-index-grid { grid-template-columns: repeat(auto-fill, minmax(min(100%, 12rem), 1fr)); }
  .choice-index-grid.illustrated { grid-template-columns: repeat(auto-fill, minmax(min(100%, 12.5rem), 1fr)); }
  fieldset { display: grid; min-width: 0; gap: .5rem; border: 0; margin: 0; padding: 0; }
  fieldset:has(.choice-source-heading) { gap: .85rem; }
  legend { margin-block-end: .5rem; font-weight: 650; }
  .choice-source-heading { margin: 0; font-size: .9rem; font-weight: 650; color: var(--muted); }
  .visually-hidden { position: absolute; width: 1px; height: 1px; padding: 0; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
  fieldset > p { margin: 0; }
  .choice-card {
    position: relative;
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    grid-template-rows: 1fr auto;
    min-width: 0;
    border: 1px solid var(--border);
    border-radius: .5rem;
    background: var(--surface);
    overflow-wrap: break-word;
  }
  .choice-card.selected {
    border-color: var(--selection);
    background: color-mix(in srgb, var(--selection) 10%, var(--surface));
  }
  .choice-card:has(input:focus-visible) {
    outline: 2px solid var(--focus);
    outline-offset: 2px;
  }
  .choice-label {
    grid-column: 1 / -1;
    display: grid;
    grid-template-rows: auto 1fr;
    min-width: 0;
    min-height: 44px;
    cursor: pointer;
  }
  .choice-label::after { position: absolute; inset: 0; border-radius: inherit; content: ''; }
  .choice-label.unavailable { cursor: default; }
  .choice-label :global(.species-art), .choice-copy { position: relative; z-index: 1; }
  .choice-copy {
    min-width: 0;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    align-content: start;
    align-items: center;
    gap: .25rem;
    padding: .75rem .75rem .25rem;
  }
  .choice-card:not(:has(.choice-status, .choice-detail)) .choice-copy { padding-block-end: .75rem; }
  .choice-name { font: 1.35rem/1.1 var(--heading); }
  .choice-source { font-size: .79rem; }
  input {
    position: absolute;
    inline-size: 1px;
    block-size: 1px;
    margin: 0;
    clip-path: inset(50%);
  }
  .choice-status { grid-column: 1; grid-row: 2; color: var(--muted); line-height: 1.3; align-self: center; padding: .25rem 0 .25rem .75rem; }
  .choice-unavailable { display: block; }
  .selected .choice-status { color: var(--selection); font-weight: 650; }
  .choice-detail {
    position: relative;
    z-index: 1;
    grid-column: 2;
    grid-row: 2;
    align-self: end;
    padding-inline-end: .5rem;
    padding-block-end: .25rem;
  }
  @media (max-width: 31rem) {
    .choice-index-grid, .choice-index-grid.illustrated { grid-template-columns: minmax(0, 1fr); }
    .choice-card.illustrated { grid-template-columns: 4.75rem minmax(0, 1fr) auto; }
    .choice-card.illustrated .choice-label { display: contents; }
    .choice-card.illustrated .choice-copy { grid-column: 2 / -1; }
    .choice-card.illustrated .choice-status { grid-column: 2; }
    .choice-card.illustrated .choice-detail { grid-column: 3; }
  }
  @media (max-width: 20rem) {
    .choice-card.illustrated { grid-template-columns: 3.25rem minmax(0, 1fr); }
    .choice-card.illustrated .choice-detail { grid-column: 2; grid-row: 3; justify-self: start; }
  }
</style>
