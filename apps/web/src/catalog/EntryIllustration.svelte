<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { sessionInvalidEvent } from '../ui/api';
  import type { EntryIllustrationView } from './api';

  let { illustration, src, onUnavailable }: {
    illustration: EntryIllustrationView;
    src?: string;
    onUnavailable: (url: string) => void;
  } = $props();

  const imageId = $props.id();
  let figure = $state<HTMLElement>();
  let enlargeButton = $state<HTMLButtonElement>();
  let retryButton = $state<HTMLButtonElement>();
  let imageUrl = $state<string>();
  let phase = $state<'idle' | 'loading' | 'ready' | 'failed' | 'unavailable'>('idle');
  let expanded = $state(false);
  let retrying = $state(false);
  let controller: AbortController | undefined;

  function discardImage() {
    if (imageUrl) URL.revokeObjectURL(imageUrl);
    imageUrl = undefined;
    expanded = false;
  }

  async function imageReady() {
    const focusControl = retrying && document.activeElement === retryButton;
    retrying = false;
    phase = 'ready';
    if (focusControl) {
      await tick();
      enlargeButton?.focus();
    }
  }

  function imageFailed(next: 'failed' | 'unavailable' = 'failed') {
    discardImage();
    retrying = false;
    phase = next;
  }

  async function load() {
    if (!src || phase === 'loading') return;
    controller?.abort();
    const request = new AbortController();
    controller = request;
    phase = 'loading';
    try {
      const response = await fetch(src, {
        credentials: 'same-origin',
        cache: 'no-store',
        redirect: 'error',
        signal: request.signal,
      });
      if (request.signal.aborted) return;
      if (response.status === 401 || response.status === 403 || response.status === 404) {
        imageFailed('unavailable');
        onUnavailable(src);
        if (response.status === 401) window.dispatchEvent(new Event(sessionInvalidEvent));
        return;
      }
      if (!response.ok || !response.headers.get('Content-Type')?.toLowerCase().startsWith('image/')) {
        imageFailed();
        return;
      }
      const image = await response.blob();
      if (!request.signal.aborted) imageUrl = URL.createObjectURL(image);
    } catch {
      if (!request.signal.aborted) imageFailed();
    }
  }

  function retry() {
    if (phase === 'loading') return;
    retrying = true;
    void load();
  }

  onMount(() => {
    if (!src) {
      imageFailed();
      return;
    }
    const observer = typeof IntersectionObserver === 'undefined' ? undefined : new IntersectionObserver(entries => {
      if (entries.some(entry => entry.isIntersecting)) {
        observer?.disconnect();
        void load();
      }
    });
    if (figure && observer) observer.observe(figure);
    else void load();
    return () => {
      observer?.disconnect();
      controller?.abort();
      discardImage();
    };
  });
</script>

<figure bind:this={figure}>
  <figcaption class="catalog-stack">
    {#if phase === 'ready'}
      <div class="catalog-actions">
        <button type="button" class="shell-button shell-plain" aria-expanded={expanded} aria-controls={imageId}
          bind:this={enlargeButton} onclick={() => { expanded = !expanded; }}>
          {expanded ? 'Adatta alla pagina' : 'Ingrandisci illustrazione'}
        </button>
      </div>
      {#if expanded}
        <p class="catalog-muted">Scorri l’illustrazione per vedere i dettagli.</p>
      {/if}
    {:else if phase === 'failed'}
      <div role="status" class="catalog-stack">
        <p>Impossibile caricare l’illustrazione.</p>
        <p class="catalog-muted" lang={illustration.language}>{illustration.alt}</p>
      </div>
    {:else if phase === 'unavailable'}
      <p class="catalog-muted" role="status">Illustrazione non disponibile.</p>
    {:else if phase === 'loading'}
      <p class="catalog-muted" role="status">Caricamento dell’illustrazione…</p>
    {/if}
    {#if src && (phase === 'failed' || retrying)}
      <div class="catalog-actions">
        <button type="button" class="shell-button shell-plain" bind:this={retryButton}
          aria-disabled={phase === 'loading'} onclick={retry}>Riprova</button>
      </div>
    {/if}
  </figcaption>
  {#if phase !== 'failed' && phase !== 'unavailable'}
    <!-- svelte-ignore a11y_no_noninteractive_tabindex (the enlarged region scrolls with the keyboard) -->
    <div id={imageId} class="illustration-frame" class:expanded role={expanded ? 'region' : undefined}
      aria-label={expanded ? 'Illustrazione ingrandita' : undefined} tabindex={expanded ? 0 : undefined}>
      {#if imageUrl}
        <img src={imageUrl} alt={illustration.alt} lang={illustration.language} decoding="async" loading="lazy"
          onload={imageReady} onerror={() => imageFailed()} />
      {/if}
    </div>
  {/if}
</figure>

<style>
  figure {
    display: grid;
    min-inline-size: 0;
    margin: 0;
    overflow: hidden;
    border: 1px solid var(--border);
    border-radius: .35rem;
    background: var(--bg);
  }

  figcaption:not(:empty) {
    padding: .3rem .6rem;
  }

  figure:has([role='status']) figcaption {
    padding: .65rem;
  }

  .illustration-frame {
    display: grid;
    place-items: center;
    min-block-size: 6rem;
    min-inline-size: 0;
    max-inline-size: 100%;
    overflow: hidden;
  }

  .illustration-frame img {
    display: block;
    max-inline-size: 100%;
    block-size: auto;
  }

  .illustration-frame.expanded {
    display: block;
    max-block-size: min(72dvh, 60rem);
    overflow: auto;
  }

  .illustration-frame.expanded img {
    min-inline-size: max(56rem, 150%);
    max-inline-size: none;
  }

  .illustration-frame:focus-visible {
    outline-offset: -3px;
  }
</style>
