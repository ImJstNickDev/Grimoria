<script module lang="ts">
  import type { IconName } from './Icon.svelte';

  export type NavigationDestination<Id extends string> = {label: string; icon?: IconName} &
    ({id: Id} | {id: null; unavailable: string});
</script>

<script lang="ts" generics="Id extends string">
  import Icon from './Icon.svelte';

  let { label, destinations, current, controls, onNavigate, placement, inFlow = false,
    class: className, element = $bindable() }: {
    label: string;
    destinations: readonly NavigationDestination<Id>[];
    current: Id | undefined;
    controls: string;
    onNavigate: (id: Id) => void;
    placement: 'top' | 'bottom';
    inFlow?: boolean;
    class?: string;
    element?: HTMLElement;
  } = $props();
  const uid = $props.id();
</script>

<nav class={className} class:top={placement === 'top'} class:bottom={placement === 'bottom'} class:in-flow={inFlow}
  aria-label={label} bind:this={element}>
  <div class="destinations">
    {#each destinations as destination, index (destination.id ?? destination.label)}
      {@const availability = `${uid}-availability-${index}`}
      {#if 'unavailable' in destination}
        <button type="button" disabled aria-label={destination.label} aria-describedby={availability}>
          {#if destination.icon}<Icon name={destination.icon} />{/if}
          <span>{destination.label}</span>
          <small id={availability}>{destination.unavailable}</small>
        </button>
      {:else}
        {@const id = destination.id}
        <button type="button" aria-current={current === id ? 'page' : undefined} aria-controls={controls} onclick={() => onNavigate(id)}>
          {#if destination.icon}<Icon name={destination.icon} />{/if}
          <span>{destination.label}</span>
        </button>
      {/if}
    {/each}
  </div>
</nav>

<style>
  nav {
    min-width: 0;
    overflow-x: auto;
    scrollbar-width: thin;
  }

  button {
    min-block-size: var(--control-min, 2.75rem);
    min-inline-size: var(--control-min, 2.75rem);
    border: 1px solid transparent;
    border-radius: .4rem;
    color: var(--muted);
    background: transparent;
    font: 600 .88rem/1.2 var(--sans);
  }

  button:hover:not(:disabled, [aria-current='page']) {
    color: var(--ink);
    background: var(--raised);
  }

  button[aria-current='page'] {
    border-color: var(--border-strong, var(--gold));
    color: var(--on-selection, var(--ink));
    background: var(--selection, var(--raised));
  }

  .top {
    padding: .28rem;
    border-block-end: 1px solid var(--border);
  }

  .top .destinations {
    display: flex;
    gap: .18rem;
  }

  .top button {
    flex: 0 0 auto;
    padding: .48rem .7rem;
  }

  .bottom {
    position: fixed;
    z-index: var(--layer-sticky, 10);
    inset: auto 0 0;
    padding: .32rem max(.5rem, env(safe-area-inset-right)) max(.32rem, env(safe-area-inset-bottom)) max(.5rem, env(safe-area-inset-left));
    border-block-start: 1px solid var(--border);
    background: var(--surface);
  }

  .bottom.in-flow {
    position: static;
  }

  .bottom .destinations {
    display: grid;
    grid-auto-columns: minmax(4.2rem, 1fr);
    grid-auto-flow: column;
    gap: .2rem;
    max-inline-size: 32rem;
    margin-inline: auto;
  }

  .bottom button {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: .18rem;
    padding: .35rem .15rem;
    font-size: .82rem;
  }

  .bottom small {
    font-size: .66rem;
    font-weight: 400;
  }

  .bottom button:focus-visible {
    outline-offset: -2px;
  }

  .bottom button[aria-current='page']:focus-visible {
    outline-color: currentColor;
  }

  @media (forced-colors: active) {
    button[aria-current='page'] {
      border-color: Highlight;
      color: Highlight;
    }

    button:disabled {
      color: GrayText;
    }
  }
</style>
