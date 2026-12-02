<script lang="ts">
  import { tick, untrack, type Snippet } from 'svelte';
  import { readEntry, type CatalogDetail } from '../../catalog/api';
  import EntryFacts from '../../catalog/EntryFacts.svelte';
  import { builderError, referenceKey, type EntryRef } from '../api';
  import type { ChoiceEntryReader } from './choice-entry-reader';

  let {campaignId, catalogRevision, reference, releaseId, label, compact = false, preview = false,
    showMetadata = true, showFacts = true, factsFirst = false, children, readDetails}: {
    campaignId: string;
    catalogRevision?: number;
    reference: EntryRef & {releaseId?: string};
    releaseId?: string;
    label?: string;
    compact?: boolean;
    preview?: boolean;
    showMetadata?: boolean;
    showFacts?: boolean;
    factsFirst?: boolean;
    children?: Snippet<[CatalogDetail]>;
    readDetails?: ChoiceEntryReader['read'];
  } = $props();

  let item = $state<CatalogDetail | null>(null);
  let error = $state('');
  let retry = $state(0);
  let retrying = $state(false);
  let retryButton = $state<HTMLButtonElement>();
  let section = $state<HTMLElement>();
  const identity = $derived(referenceKey(reference));
  const release = $derived(releaseId ?? reference.releaseId);
  const includeLinks = $derived(children !== undefined);
  const scope = $derived.by(() => [campaignId, catalogRevision, identity, release, includeLinks].join('\0'));

  function retryDetails() {
    if (retrying) return;
    retrying = true;
    retry++;
  }

  $effect(() => {
    void retry;
    const activeScope = scope;
    const controller = new AbortController();
    const [campaign, target, requestedLinks, reader] = untrack(() => [
      campaignId, {...reference, releaseId: release}, includeLinks, readDetails,
    ] as const);
    const current = () => !controller.signal.aborted && activeScope === scope;
    item = null;
    error = '';
    const reading = reader ? untrack(() => reader(target, requestedLinks))
      : readEntry(campaign, {...target, includeLinks: requestedLinks}, undefined, controller.signal);
    reading
      .then(async detail => {
        if (!current()) return;
        if (detail.id !== target.entryId || detail.packId !== target.packId || detail.version !== target.packVersion
          || detail.revision !== target.revision || (target.releaseId && detail.releaseId !== target.releaseId)) {
          error = 'La revisione selezionata non è disponibile.';
          return;
        }
        const restoreFocus = document.activeElement === retryButton;
        item = detail;
        if (restoreFocus) {
          await tick();
          if (current()) section?.focus();
        }
      })
      .catch(cause => {
        if (current()) error = builderError(cause, 'La voce del Compendium non è disponibile.');
      })
      .finally(() => { if (current()) retrying = false; });
    return () => controller.abort();
  });
</script>

<section class="step-entry" aria-label={label ?? 'Dettagli dal Compendium'} bind:this={section} tabindex="-1">
  {#if error}
    <p role="status" class="campaign-problem">{error}</p>
  {:else if item}
    {#if showMetadata}
      <h4 lang={item.language}>{item.name}</h4>
      <p class="campaign-muted">{item.sourceName} · {item.edition}</p>
    {/if}
    {#if factsFirst}{@render children?.(item)}{/if}
    {#if preview && item.description.length > 280}
      <p class="entry-text reading-prose excerpt" lang={item.language}>{item.description.slice(0, 280).replace(/\s+\S*$/, '')}…</p>
      <details>
        <summary>Descrizione completa dal Compendium</summary>
        <p class="entry-text reading-prose" lang={item.language}>{item.description}</p>
      </details>
    {:else if compact && item.description.length > 280}
      <details>
        <summary>Descrizione completa</summary>
        <p class="entry-text reading-prose" lang={item.language}>{item.description}</p>
      </details>
    {:else if item.description}
      <p class="entry-text reading-prose" lang={item.language}>{item.description}</p>
    {/if}
    {#if !factsFirst && children}{@render children(item)}
    {:else if !children && showFacts && Object.keys(item.data).length}
      <details><summary>Dati della voce</summary><EntryFacts data={item.data} language={item.language} /></details>
    {/if}
  {:else}<p role="status" class="campaign-muted">Caricamento della voce…</p>{/if}
  {#if error || (retrying && !item)}
    <button type="button" bind:this={retryButton} aria-disabled={retrying} onclick={retryDetails}>Riprova</button>
  {/if}
</section>

<style>
  .step-entry { min-width: 0; overflow-wrap: anywhere; }
  .step-entry h4 { margin: 0 0 .25rem; font-family: var(--heading); font-weight: 400; }
  .step-entry p { margin: .35rem 0; }
  .entry-text { white-space: pre-line; line-height: 1.55; }
  .excerpt:has(+ details[open]) { display: none; }
  details { margin-top: .5rem; }
</style>
