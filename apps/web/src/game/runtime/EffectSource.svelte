<script lang="ts">
  import type { EntryRef } from '../../builder/api';
  import { readEntry, type CatalogDetail } from '../../catalog/api';
  import EntryFacts from '../../catalog/EntryFacts.svelte';
  import { errorMessage } from '../../ui/api';

  let {campaignId, reference, revision}: {campaignId: string; reference: EntryRef; revision: number} = $props();
  let open = $state(false);
  let detail = $state.raw<CatalogDetail | null>(null);
  let problem = $state('');
  const uid = $props.id();

  $effect(() => {
    void revision;
    detail = null;
    problem = '';
    if (!open) return;
    const controller = new AbortController();
    const pin = reference;
    readEntry(campaignId, pin, undefined, controller.signal).then(entry => {
      if (controller.signal.aborted) return;
      if (entry.id === pin.entryId && entry.packId === pin.packId && entry.version === pin.packVersion && entry.revision === pin.revision) {
        detail = entry;
      } else problem = 'La revisione fissata sulla scheda non è disponibile.';
    }).catch(error => {
      if (!controller.signal.aborted) problem = errorMessage(error, 'La fonte non è disponibile.');
    });
    return () => controller.abort();
  });
</script>

<button type="button" class="shell-button shell-plain" aria-expanded={open} aria-controls={uid} onclick={() => open = !open}>
  {open ? 'Chiudi fonte' : 'Consulta fonte'}
</button>
<div id={uid} hidden={!open}>
  {#if detail}
    <h4>{detail.name}</h4>
    {#if detail.description}<p class="reading-prose" lang={detail.language}>{detail.description}</p>{/if}
    <EntryFacts data={detail.data} language={detail.language} />
  {:else if problem}<p role="alert">{problem}</p>
  {:else if open}<p role="status">Lettura della fonte…</p>{/if}
</div>

<style>
  button { margin-block-start: var(--space-2); }
  h4 { margin: var(--space-2) 0; font: var(--subsection-size)/1.2 var(--heading); }
  p { overflow-wrap: anywhere; }
</style>
