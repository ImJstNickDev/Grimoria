<script lang="ts">
  import { campaignPath } from '../../campaigns/api';
  import { sessionInvalidEvent } from '../../ui/api';
  import type { EntryRef } from '../api';

  let {campaignId, catalogRevision, reference, src}: {
    campaignId: string;
    catalogRevision?: number;
    reference: EntryRef;
    src?: string;
  } = $props();
  let frame = $state<HTMLElement>();
  let image = $state<string>();

  // Rebuilt catalog rows can represent the same portrait. Only its validated URL
  // and a catalog invalidation may restart the request.
  const authorizationRevision = $derived.by(() => catalogRevision);
  const portraitUrl = $derived.by(() => {
    const prefix = `/api/v1${campaignPath(campaignId)}/catalog/entries/${encodeURIComponent(reference.entryId)}/thumbnail`;
    const target = src;
    const query = target?.startsWith(prefix + '?') ? new URLSearchParams(target.slice(prefix.length + 1)) : null;
    if (!target || !query || query.size !== 2 || query.get('revision') !== String(reference.revision)
      || !/^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/.test(query.get('releaseId') ?? '')) return;
    return target;
  });

  $effect(() => {
    void authorizationRevision;
    const target = portraitUrl;
    if (!target) return;
    const controller = new AbortController();
    let blobUrl: string | undefined;
    async function load(url: string) {
      try {
        const response = await fetch(url, {credentials: 'same-origin', cache: 'no-store', redirect: 'error', signal: controller.signal});
        if (controller.signal.aborted) return;
        if (response.status === 401) window.dispatchEvent(new Event(sessionInvalidEvent));
        if (!response.ok || response.headers.get('Content-Type')?.toLowerCase() !== 'image/webp') return;
        const blob = await response.blob();
        if (controller.signal.aborted) return;
        image = blobUrl = URL.createObjectURL(blob);
      } catch {
        // The portrait keeps its placeholder if it cannot be loaded.
      }
    }
    const observer = typeof IntersectionObserver === 'undefined' ? undefined : new IntersectionObserver(records => {
      if (!records.some(record => record.isIntersecting)) return;
      observer?.disconnect();
      void load(target);
    });
    if (frame && observer) observer.observe(frame);
    else void load(target);
    return () => {
      observer?.disconnect();
      controller.abort();
      if (blobUrl) URL.revokeObjectURL(blobUrl);
      image = undefined;
    };
  });
</script>

<span class="species-art" aria-hidden="true" bind:this={frame}>
  {#if image}<img src={image} alt="" width="320" height="320" decoding="async" onerror={() => { image = undefined; }} />
  {:else}<span class="species-placeholder">◇</span>{/if}
</span>

<style>
  .species-art {
    display: grid;
    place-items: center;
    width: 100%;
    height: clamp(5rem, 16vw, 9.5rem);
    overflow: hidden;
    border-radius: .48rem .48rem 0 0;
    background: radial-gradient(ellipse at 50% 25%, color-mix(in srgb, var(--gold) 13%, var(--raised)), var(--raised));
    border-block-end: 1px solid var(--border);
  }
  .species-art img { display: block; width: 100%; height: 100%; object-fit: contain; }
  .species-placeholder { color: var(--muted); font: 1.8rem/1 var(--heading); }
  @media (max-width: 31rem) {
    .species-art { height: 100%; min-height: 5rem; grid-row: 1 / 3; border-radius: .48rem 0 0 .48rem; border: 0; }
  }
</style>
