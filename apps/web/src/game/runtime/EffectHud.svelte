<script lang="ts">
  import { untrack, type Snippet } from 'svelte';
  import Icon from '../../ui/Icon.svelte';
  import { createBackdropDismissal, campaignOverlays } from '../../ui/overlay-session';
  import type { CompanionEffect } from './model';
  import { effectDurationLabel } from './effect-model';

  let {
    open, effects, onclose, restoreFocus = () => true, management, actions, activeConcentration, editing = false, ready = true,
  }: {
    open: boolean;
    effects: readonly CompanionEffect[];
    onclose: () => void;
    restoreFocus?: () => boolean;
    management?: Snippet;
    activeConcentration?: Snippet;
    actions?: Snippet<[string]>;
    editing?: boolean;
    ready?: boolean;
  } = $props();

  const uid = $props.id();
  let dialog = $state<HTMLDialogElement>();
  let closeButton = $state<HTMLButtonElement>();
  const concentrationEffects = $derived(effects.filter(effect => effect.concentration));
  const conditions = $derived(effects.filter(effect => !effect.concentration && effect.condition));
  const otherEffects = $derived(effects.filter(effect => !effect.concentration && !effect.condition));
  const backdrop = createBackdropDismissal();
  let backdropTap = false;

  $effect(() => {
    const surface = dialog;
    const dismiss = closeButton;
    if (!surface || !dismiss || !open) return;

    const opener = document.activeElement;
    backdropTap = false;
    const unregister = campaignOverlays.register(onclose);
    surface.showModal();
    dismiss.focus({ preventScroll: true });

    return () => {
      unregister();
      surface.close();
      if (!untrack(restoreFocus)) return;
      if (opener instanceof HTMLElement && opener !== document.body && opener.isConnected && !opener.closest('[inert]')) {
        opener.focus({ preventScroll: true });
      } else {
        document.querySelector<HTMLElement>('[data-effects-trigger]:not([inert] *)')?.focus({ preventScroll: true });
      }
    };
  });

  function onBackdrop(event: MouseEvent) {
    if (!dialog || event.target !== dialog) return false;
    const rect = dialog.getBoundingClientRect();
    return event.clientX < rect.left || event.clientX >= rect.right ||
      event.clientY < rect.top || event.clientY >= rect.bottom;
  }

  function cycleFocus(event: KeyboardEvent) {
    if (event.key !== 'Tab' || !dialog || !closeButton) return;
    const controls = [...dialog.querySelectorAll<HTMLElement>('button:not(:disabled), summary, input:not(:disabled), select:not(:disabled), textarea:not(:disabled)')].filter(el => el.checkVisibility());
    const last = controls.at(-1) ?? closeButton;
    if ((event.shiftKey && document.activeElement === closeButton) ||
        (!event.shiftKey && document.activeElement === last)) {
      event.preventDefault();
      (event.shiftKey ? last : closeButton).focus();
    }
  }
</script>

{#snippet effectList(heading: string, entries: readonly CompanionEffect[])}
  <h3 class="group-title">{heading}</h3>
  <ul class="effects-list">
    {#each entries as effect (effect.id)}
      {@const status = effectDurationLabel(effect.duration)}
      <li data-effect-id={effect.id}>
        <details class:concentration={effect.concentration}>
          <summary aria-label={`${effect.name}, ${effect.source}, ${status.label}`}>
            <span class="effect-symbol">
              <span class="effect-glyph"><Icon name={effect.icon} size={19} /></span>
              <span class="effect-state" class:expiring={status.expiring}>{status.label}</span>
            </span>
            <span class="effect-label">
              <span class="effect-name">{effect.name}</span>
              <span class="effect-source">{effect.source}</span>
            </span>
            <span class="expand"><Icon name="chevron-right" size={15} /></span>
          </summary>
          <div class="effect-description">
            {#if effect.description}<p class="reading-prose">{effect.description}</p>{/if}
            {#if effect.ruling}<p>{effect.ruling}</p>{/if}
            {#if effect.modifiers.length}
              <h4>Modificatori</h4>
              <ul>
                {#each effect.modifiers as modifier}<li>{modifier}</li>{/each}
              </ul>
            {/if}
            {@render actions?.(effect.id)}
          </div>
        </details>
      </li>
    {/each}
  </ul>
{/snippet}

{#if open}
  <dialog
    class="effects-drawer"
    bind:this={dialog}
    aria-labelledby={uid}
    oncancel={(event) => { event.preventDefault(); onclose(); }}
    onkeydown={cycleFocus}
    onpointerdown={(event) => { backdropTap = false; backdrop.start(event, onBackdrop(event)); }}
    onpointermove={backdrop.move}
    onpointercancel={backdrop.cancel}
    onpointerup={(event) => { backdropTap = backdrop.finish(event, onBackdrop(event)); }}
    onwheel={() => backdrop.cancel()}
    onclick={(event) => {
      if (backdropTap && onBackdrop(event)) onclose();
      backdropTap = false;
    }}
  >
    <div class="drawer-content">
      <header class="drawer-heading">
        <h2 id={uid}>Effetti attivi</h2>
        <button class="shell-button shell-plain exit" type="button" aria-label="Chiudi effetti" bind:this={closeButton} onclick={onclose}>
          <Icon name="x" />
        </button>
      </header>
      <div class="drawer-scroll">
        {#if !editing}
          {@render activeConcentration?.()}
          {#if conditions.length}{@render effectList('Condizioni', conditions)}{/if}
          {#if concentrationEffects.length}{@render effectList(activeConcentration ? 'Effetti in concentrazione' : 'Concentrazione', concentrationEffects)}{/if}
          {#if otherEffects.length}{@render effectList('Altri effetti', otherEffects)}{/if}
          {#if ready && !effects.length && !activeConcentration}
            <p class="empty">Nessun effetto attivo.</p>
          {/if}
        {/if}
        {@render management?.()}
      </div>
    </div>
  </dialog>
{/if}

<style>
  :global(html) { scrollbar-gutter: stable; }
  :global(html:has(.effects-drawer[open])) { overflow: hidden; }

  .effects-drawer {
    position: fixed;
    inset: 0 0 0 auto;
    margin: 0;
    inline-size: min(24rem, 100%);
    max-inline-size: none;
    block-size: 100dvh;
    max-block-size: none;
    padding: 0;
    border: 0;
    border-inline-start: 1px solid var(--border-strong);
    overflow: hidden;
    color: var(--ink);
    background: var(--surface);
    box-shadow: var(--shadow);
  }

  .effects-drawer[open] { animation: drawer-enter var(--duration-dialog) var(--ease-standard); }
  .effects-drawer::backdrop { background: var(--backdrop); }

  @keyframes drawer-enter {
    from { transform: translateX(1rem); opacity: 0; }
  }

  .drawer-content {
    display: grid;
    grid-template-rows: auto minmax(0, 1fr);
    block-size: 100%;
  }

  .drawer-heading {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: var(--space-3);
    min-inline-size: 0;
    padding: max(env(safe-area-inset-top), var(--space-4))
      max(env(safe-area-inset-right), var(--space-4)) var(--space-3)
      max(env(safe-area-inset-left), var(--space-5));
    border-block-end: 1px solid var(--border-strong);
  }

  h2 {
    margin: 0;
    font: 1.65rem/1.1 var(--heading);
  }

  .exit {
    display: grid;
    place-items: center;
    flex: none;
    inline-size: 2.75rem;
    block-size: 2.75rem;
    padding: 0;
    color: var(--muted);
  }

  .drawer-scroll {
    overflow: auto;
    overscroll-behavior: contain;
    padding-block-end: max(env(safe-area-inset-bottom), var(--space-4));
    padding-inline: max(env(safe-area-inset-left), var(--space-4)) max(env(safe-area-inset-right), var(--space-4));
  }

  .effects-list {
    list-style: none;
    margin: 0;
    padding: 0;
  }

  .effects-list > li { border-block-end: 1px solid var(--border); }

  .group-title {
    margin: var(--space-4) var(--space-1) var(--space-1);
    color: var(--muted);
    font: var(--weight-semibold) var(--label-size)/1.3 var(--sans);
  }

  summary {
    display: grid;
    grid-template-columns: 3rem minmax(0, 1fr) auto;
    align-items: center;
    gap: var(--space-3);
    min-block-size: 4.75rem;
    padding: var(--space-3) var(--space-1);
    cursor: pointer;
    list-style: none;
  }

  summary::-webkit-details-marker { display: none; }
  summary:hover { background: var(--raised); }
  summary:focus-visible { outline-offset: -2px; }

  .effect-symbol {
    display: grid;
    justify-items: center;
    gap: var(--space-1);
  }

  .effect-glyph {
    display: grid;
    place-items: center;
    inline-size: var(--space-8);
    block-size: var(--space-8);
    color: var(--muted);
  }

  .concentration .effect-glyph {
    color: var(--concentration);
    border: 1px solid color-mix(in srgb, var(--concentration) 40%, var(--border));
    border-radius: var(--radius-control);
    background: color-mix(in srgb, var(--concentration) 9%, var(--surface));
  }

  .effect-label {
    display: grid;
    gap: var(--space-1);
    overflow-wrap: anywhere;
  }
  .effect-name { font: 1rem/1.16 var(--heading); }
  .effect-source,
  .effect-state {
    color: var(--muted);
    font: var(--caption-size)/var(--caption-line-height) var(--sans);
  }
  .effect-state { font-variant-numeric: var(--numeric); text-align: center; }
  .effect-state.expiring { color: var(--warning); font-weight: var(--weight-semibold); }
  .expand {
    display: grid;
    place-items: center;
    color: var(--muted);
    transition: transform var(--duration-feedback) var(--ease-standard);
  }
  details[open] .expand { transform: rotate(90deg); }

  .effect-description {
    margin: 0 var(--space-1) var(--space-4) var(--space-12);
    padding: var(--space-3) var(--space-3) var(--space-3) var(--space-4);
    border-inline-start: 1px solid var(--border-strong);
    background: var(--bg);
  }
  .effect-description p { margin: 0 0 var(--space-3); }
  .effect-description h4 {
    margin: 0 0 var(--space-1);
    font: var(--weight-semibold) var(--label-size)/1.3 var(--sans);
  }
  .effect-description ul {
    margin: 0;
    padding-inline-start: var(--space-4);
    color: var(--muted);
    font-size: var(--label-size);
  }
  .effect-description li + li { margin-block-start: var(--space-1); }

  .empty {
    margin: var(--space-5) var(--space-1);
    color: var(--muted);
  }

  @media (max-width: 32rem) {
    .effects-drawer { inline-size: 100%; border-inline-start: 0; }
  }

  @media (prefers-reduced-motion: reduce) {
    .effects-drawer[open] { animation: none; }
    .expand { transition: none; }
  }
</style>
