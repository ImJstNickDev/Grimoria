<script lang="ts">
  import type { Snippet } from 'svelte';
  import { readEntry, type CatalogDetail } from '../../catalog/api';
  import EntryFacts from '../../catalog/EntryFacts.svelte';
  import { builderError, referenceKey, type EntryRef } from '../api';

  let {campaignId, catalogRevision, reference, releaseId, label, compact = false, children}: {
    campaignId: string;
    catalogRevision?: number;
    reference: EntryRef & {releaseId?: string};
    releaseId?: string;
    label?: string;
    compact?: boolean;
    children?: Snippet<[CatalogDetail]>;
  } = $props();

  let item = $state<CatalogDetail | null>(null);
  let error = $state('');
  let retry = $state(0);

  $effect(() => {
    void retry;
    const revision = catalogRevision;
    const campaign = campaignId;
    const controller = new AbortController();
    const ref = reference;
    const release = releaseId ?? ref.releaseId;
    const key = referenceKey(ref);
    const current = () => !controller.signal.aborted && campaign === campaignId && revision === catalogRevision
      && key === referenceKey(reference) && release === (releaseId ?? reference.releaseId);
    item = null;
    error = '';
    readEntry(campaign, {...ref, releaseId: release, includeLinks: children !== undefined}, undefined, controller.signal)
      .then(detail => {
        if (!current()) return;
        if (detail.id !== ref.entryId || detail.packId !== ref.packId || detail.version !== ref.packVersion
          || detail.revision !== ref.revision || (release && detail.releaseId !== release)) {
          error = 'La revisione selezionata non è disponibile.';
          return;
        }
        item = detail;
      })
      .catch(cause => {
        if (current()) error = builderError(cause, 'La voce del Compendium non è disponibile.');
      });
    return () => controller.abort();
  });
</script>

<section class="step-entry" aria-label={label ?? 'Dettagli dal Compendium'}>
  {#if error}
    <p role="status" class="campaign-problem">{error}</p>
    <button type="button" onclick={() => retry++}>Riprova</button>
  {:else if item}
    <h4 lang={item.language}>{item.name}</h4>
    <p class="campaign-muted">{item.sourceName} · {item.edition}</p>
    {#if compact && item.description.length > 280}
      <details>
        <summary>Descrizione completa</summary>
        <p class="entry-text" lang={item.language}>{item.description}</p>
      </details>
    {:else if item.description}
      <p class="entry-text" lang={item.language}>{item.description}</p>
    {/if}
    {#if children}{@render children(item)}
    {:else if Object.keys(item.data).length}
      <details><summary>Dati della voce</summary><EntryFacts data={item.data} language={item.language} /></details>
    {/if}
  {:else}<p role="status" class="campaign-muted">Caricamento della voce…</p>{/if}
</section>

<style>
  .step-entry { min-width: 0; overflow-wrap: anywhere; }
  .step-entry h4 { margin: 0 0 .25rem; }
  .step-entry p { margin: .35rem 0; }
  .entry-text { white-space: pre-line; line-height: 1.55; }
  details { margin-top: .5rem; }
</style>
