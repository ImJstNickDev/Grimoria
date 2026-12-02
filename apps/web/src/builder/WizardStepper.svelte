<script lang="ts">
  import Icon from '../ui/Icon.svelte';
  import type { wizardProgress } from './draft-session';
  import type { WizardStep } from './step-types';

  let {progress, step, navigationDisabled, onJump}: {
    progress: ReturnType<typeof wizardProgress>;
    step: WizardStep;
    navigationDisabled: boolean;
    onJump: (step: WizardStep) => void;
  } = $props();

  const uid = $props.id();
  const statusLabels = {
    current: 'Corrente',
    complete: 'Completata',
    review: 'Da rivedere',
    unverified: 'Da verificare',
    future: 'Da raggiungere',
  };

  let viewport = $state<HTMLDivElement>();
  let list = $state<HTMLOListElement>();
  let overflow = $state(false);

  function showCurrent() {
    const marker = list?.querySelector('[aria-current="step"]');
    if (!viewport || !marker || !overflow) return;
    const bounds = viewport.getBoundingClientRect();
    const current = marker.getBoundingClientRect();
    if (current.left < bounds.left) viewport.scrollBy({left: current.left - bounds.left - 4});
    if (current.right > bounds.right) viewport.scrollBy({left: current.right - bounds.right + 4});
  }

  $effect(() => {
    const scroller = viewport;
    const steps = list;
    if (!scroller || !steps) return;
    const observer = new ResizeObserver(() => {
      overflow = scroller.scrollWidth > scroller.clientWidth;
      showCurrent();
    });
    observer.observe(scroller);
    observer.observe(steps);
    return () => observer.disconnect();
  });

  $effect(() => {
    void step;
    void progress.steps.length;
    showCurrent();
  });
</script>

<nav class="wizard-stepper" aria-label="Tappe della creazione guidata" aria-describedby={uid + '-progress'}>
  <p id={uid + '-progress'} class="campaign-muted">
    {#if progress.checked}{progress.completed} di {progress.steps.length} tappe completate
    {:else}Avanzamento da verificare{/if}
  </p>
  <!-- The overflow region needs a tab stop so keyboard users can scroll past the last reached step. -->
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <div class="stepper-viewport" data-wizard-steps bind:this={viewport} role="group" aria-label="Elenco delle tappe"
    tabindex={overflow ? 0 : undefined}>
    <ol bind:this={list} role="list" style:--step-columns={Math.ceil(progress.steps.length / 2)}>
      {#each progress.steps as item, index (item.id)}
        <li data-step={item.id} data-status={item.status} aria-current={item.status === 'current' ? 'step' : undefined}>
          {#snippet content()}
            <span class="step-marker" aria-hidden="true">
              {#if item.status === 'complete'}<Icon name="check" size={14} />
              {:else if item.status === 'review'}<Icon name="info" size={14} />
              {:else if item.status === 'unverified'}<Icon name="refresh-cw" size={12} />
              {:else}{index + 1}{/if}
            </span>
            <span class="step-label">{item.label}</span>
            <span class="visually-hidden">{statusLabels[item.status]}</span>
          {/snippet}
          {#if item.status === 'current' || item.status === 'future'}
            <span class="step-item">{@render content()}</span>
          {:else}
            <button type="button" class="step-item" disabled={navigationDisabled || !item.canJump}
              onclick={() => onJump(item.id)}>{@render content()}</button>
          {/if}
        </li>
      {/each}
    </ol>
  </div>
</nav>

<style>
  .wizard-stepper {
    container-type: inline-size;
    min-inline-size: 0;
  }

  .wizard-stepper > p {
    margin: 0 0 .25rem;
    font-size: .8125rem;
    font-variant-numeric: tabular-nums;
  }

  .stepper-viewport {
    position: relative;
    max-inline-size: 100%;
    overflow-x: auto;
    overscroll-behavior-inline: contain;
    scrollbar-width: thin;
    scroll-padding-inline: .25rem;
    scroll-margin-block-end: calc(var(--wizard-footer-space, 4rem) + .75rem);
  }

  ol {
    display: grid;
    grid-auto-flow: column;
    grid-auto-columns: minmax(8.5rem, 11rem);
    gap: .375rem;
    margin: 0;
    padding: .25rem;
    list-style: none;
  }

  li {
    min-inline-size: 0;
  }

  .step-item {
    display: flex;
    align-items: center;
    gap: .45rem;
    inline-size: 100%;
    min-block-size: 2.75rem;
    height: 100%;
    padding: .375rem .5rem;
    border: 1px solid var(--border);
    border-radius: .375rem;
    color: var(--ink);
    background: var(--surface);
    font: inherit;
    font-size: .8125rem;
    line-height: 1.25;
    text-align: start;
    overflow-wrap: anywhere;
  }

  .step-marker {
    display: grid;
    place-items: center;
    flex: none;
    inline-size: 1.35rem;
    block-size: 1.35rem;
    border: 1px solid currentColor;
    border-radius: 50%;
    color: var(--muted);
    font-size: .6875rem;
    font-weight: 700;
  }

  [data-status='current'] .step-item {
    border-color: var(--selection);
    background: color-mix(in srgb, var(--selection) 12%, var(--surface));
    font-weight: 700;
  }

  [data-status='current'] .step-marker {
    border-color: var(--selection);
    color: var(--on-selection);
    background: var(--selection);
  }

  [data-status='future'] .step-item {
    color: var(--muted);
    background: transparent;
  }

  [data-status='complete'] .step-marker { color: var(--success); }
  [data-status='review'] .step-marker { color: var(--warning); }

  button.step-item:not(:disabled):hover {
    border-color: var(--selection);
    background: var(--raised);
  }

  button.step-item:disabled {
    color: var(--muted);
    border-style: dashed;
  }

  .step-item:focus-visible,
  .stepper-viewport:focus-visible {
    outline: 2px solid var(--focus);
    outline-offset: -2px;
  }

  .visually-hidden {
    position: absolute;
    inline-size: 1px;
    block-size: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  @container (min-width: 52rem) {
    ol {
      grid-auto-flow: row;
      grid-template-columns: repeat(var(--step-columns), minmax(0, 1fr));
    }
  }

  @media (forced-colors: active) {
    [data-status='current'] .step-item { border-color: Highlight; }
    [data-status='current'] .step-marker { border-color: Highlight; }
  }
</style>
