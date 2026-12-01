<script lang="ts">
  import { tick, untrack, type Snippet } from 'svelte';
  import { readEntry, type CatalogDetail } from '../../catalog/api';
  import EntryFacts from '../../catalog/EntryFacts.svelte';
  import { builderError, referenceKey, type EntryRef } from '../api';

  let {campaignId, catalogRevision, reference, releaseId, label, compact = false, preview = false,
    showMetadata = true, showFacts = true, factsFirst = false, children}: {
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

  function retryDetails() {
    if (retrying) return;
    retrying = true;
    retry++;
  }

  $effect(() => {
    void retry;
    const campaign = campaignId;
    const revision = catalogRevision;
    const key = identity;
    const controller = new AbortController();
    const ref = untrack(() => ({...reference}));
    const requestedRelease = release;
    const requestedLinks = includeLinks;
    const current = () => !controller.signal.aborted && campaign === campaignId && revision === catalogRevision
      && key === identity && requestedRelease === release && requestedLinks === includeLinks;
    item = null;
    error = '';
    readEntry(campaign, {...ref, releaseId: requestedRelease, includeLinks: requestedLinks}, undefined, controller.signal)
      .then(async detail => {
        if (!current()) return;
        if (detail.id !== ref.entryId || detail.packId !== ref.packId || detail.version !== ref.packVersion
          || detail.revision !== ref.revision || (requestedRelease && detail.releaseId !== requestedRelease)) {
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
      <p class="entry-text excerpt" lang={item.language}>{item.description.slice(0, 280).replace(/\s+\S*$/, '')}…</p>
      <details>
        <summary>Descrizione completa dal Compendium</summary>
        <p class="entry-text" lang={item.language}>{item.description}</p>
      </details>
    {:else if compact && item.description.length > 280}
      <details>
        <summary>Descrizione completa</summary>
        <p class="entry-text" lang={item.language}>{item.description}</p>
      </details>
    {:else if item.description}
      <p class="entry-text" lang={item.language}>{item.description}</p>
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
  .step-entry h4 { margin: 0 0 .25rem; }
  .step-entry p { margin: .35rem 0; }
  .entry-text { white-space: pre-line; line-height: 1.55; }
  .excerpt:has(+ details[open]) { display: none; }
  details { margin-top: .5rem; }
</style>
