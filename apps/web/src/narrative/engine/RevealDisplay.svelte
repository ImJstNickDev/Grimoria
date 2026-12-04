<script lang="ts">
  import { tick } from 'svelte';
  import { read, message } from '../api';
  import DocumentReader from '../DocumentReader.svelte';
  import type { Content, Publication } from '../model';
  import Icon from '../../ui/Icon.svelte';
  import RevealArt from './RevealArt.svelte';
  import type { Reveal } from './engine-api';
  import { renderBackstory } from '../../builder/profile-markdown';
  let { campaignId, reveal, scope, preview, standalone = false, simulation = false, historical = false }: { campaignId: string; reveal: Reveal; scope: string; preview?: Content; standalone?: boolean; historical?: boolean; simulation?: boolean } = $props();
  let publication = $state<Publication>();
  let error = $state('');
  let dialog = $state<HTMLDialogElement>();
  let show = $state(false), animate = $state(false);
  let opener: HTMLElement | null = null;
  const uid = $props.id();
  $effect(() => {
    const id = reveal.publicationId;
    if (!id) return;
    const ctl = new AbortController();
    const path = simulation ? '/publications/' : '/inventory/';
    read<Publication>(campaignId, path + encodeURIComponent(id), ctl.signal).then((value) => {
      if (!ctl.signal.aborted) publication = value;
    }).catch((failure) => { if (!ctl.signal.aborted) error = message(failure); });
    return () => ctl.abort();
  });
  $effect(() => {
    const key = 'grimoria.reveal/' + scope + '/' + reveal.activationId;
    const fresh = reveal.revealedAtMs === undefined || Math.abs(Date.now() - reveal.revealedAtMs) < 8000;
    if (historical || !fresh) return;
    try {
      if (sessionStorage.getItem(key)) return;
      sessionStorage.setItem(key, 'seen');
    } catch {
      // A restricted browser can still show the authorized reveal in the current view.
    }
    animate = reveal.animation !== 'none';
    if (reveal.surface !== 'card' && !standalone) void open(animate);
  });
  async function open(withMotion: boolean, source?: HTMLElement) {
    opener = source ?? null;
    animate = withMotion;
    show = true;
    await tick();
    dialog?.showModal();
  }
  function close() {
    dialog?.close();
    show = false;
    animate = false;
    opener?.focus({ preventScroll: true });
  }
</script>

{#snippet artifact(motion: boolean)}
  <div class="ne-artifact" class:ne-artifact-motion={motion} data-animation={reveal.animation} style:--ne-motion={reveal.durationMs ? `${reveal.durationMs}ms` : undefined}>
    <RevealArt animation={reveal.animation} animate={motion} />
    <div class="ne-secret-value">
      {#if reveal.kind === 'image' || reveal.kind === 'document'}
        {#if preview}<DocumentReader {campaignId} content={preview} />
        {:else if publication}<DocumentReader {campaignId} content={publication.content} citedPublication={publication} />
        {:else if error}<p role="alert">{error}</p>
        {:else if reveal.publicationId}<p role="status">Apertura del contenuto…</p>
        {:else}<p>Contenuto rivelato.</p>{/if}
      {:else if reveal.kind === 'code'}<code>{reveal.secret}</code>
      {:else if reveal.kind === 'identity'}<p class="ne-secret-identity">{reveal.secret}</p>
      {:else}<div class="n-prose">{@html renderBackstory(reveal.secret ?? '')}</div>{/if}
    </div>
  </div>
{/snippet}

<article class="ne-reveal-receipt" aria-label={reveal.title}>
  <header><span class="ne-reveal-token"><Icon name="eye" size={18} /></span><div><p>Segreto rivelato</p><h3>{reveal.title}</h3></div></header>
  {#if reveal.surface === 'card' || standalone || historical}
    {@render artifact(animate)}
  {:else}
    <button class="n-link" type="button" onclick={(event) => open(false, event.currentTarget)}>Rileggi il segreto<Icon name="chevron-right" size={16} /></button>
  {/if}
</article>
{#if show}
  <dialog class="narrative ne-reveal-dialog" class:ne-reveal-full={reveal.surface === 'fullscreen'} aria-labelledby={uid} bind:this={dialog} oncancel={(event) => { event.preventDefault(); close(); }}>
    <div class="ne-reveal-stage"><header><p>Segreto rivelato</p><h2 id={uid}>{reveal.title}</h2></header>
      {@render artifact(animate)}
      <button class="n-primary" type="button" onclick={close}>Torna alla Diretta</button>
    </div>
  </dialog>
{/if}
