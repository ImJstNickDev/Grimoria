<script lang="ts">
  import type { StepProps } from '../step-types';
  import LevelDie from './LevelDie.svelte';

  let {input, disabled, targetLevel, onTargetLevel}: Pick<StepProps, 'input' | 'disabled'> & {
    targetLevel: number;
    onTargetLevel: (level: number) => void;
  } = $props();

  const id = $props.id();
  const minimum = 1;
  const maximum = 20;
  const levelKeys = new Set(['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', 'Home', 'End', 'PageUp', 'PageDown']);
  const heldKeys = new Set<string>();
  type Gesture = {start: number; level: number; cancelled?: boolean} & (
    {source: 'pointer'; pointerId: number} | {source: 'keyboard'}
  );
  let slider = $state<HTMLInputElement>();
  let gesture = $state<Gesture | null>(null);
  let reducedFrom = $state<number | null>(null);
  const level = $derived(gesture && !gesture.cancelled && !disabled && gesture.start === targetLevel ? gesture.level : targetLevel);
  const progress = $derived(`${(level - minimum) / (maximum - minimum) * 100}%`);

  // Preview movement locally. The builder trims progression and recalculates on each commit.
  function chooseLevel(next: number) {
    if (disabled || next === targetLevel || !Number.isInteger(next) || next < minimum || next > maximum) return;
    const removesLevels = input.classes.length > next
      || Object.keys(input.hpRolls ?? {}).some(rolledLevel => Number(rolledLevel) > next);
    if (removesLevels) reducedFrom = reducedFrom ?? targetLevel;
    onTargetLevel(next);
  }

  function previewLevel(event: Event & {currentTarget: HTMLInputElement}) {
    const next = event.currentTarget.valueAsNumber;
    if (!gesture) {
      chooseLevel(next);
    } else if (gesture.cancelled || disabled || gesture.start !== targetLevel) {
      event.currentTarget.valueAsNumber = targetLevel;
    } else {
      gesture.level = next;
    }
  }

  function resetGesture() {
    if (gesture) gesture.cancelled = true;
    if (slider) slider.valueAsNumber = targetLevel;
  }

  function finishGesture() {
    const finished = gesture;
    gesture = null;
    heldKeys.clear();
    if (finished && !finished.cancelled && finished.start === targetLevel) chooseLevel(finished.level);
  }

  function startPointer(event: PointerEvent) {
    if (disabled || !event.isPrimary || event.button !== 0) return;
    heldKeys.clear();
    gesture = {source: 'pointer', pointerId: event.pointerId, start: targetLevel, level: targetLevel};
  }

  function finishPointer(event: PointerEvent) {
    if (gesture?.source !== 'pointer' || gesture.pointerId !== event.pointerId) return;
    if (event.type === 'pointercancel') resetGesture();
    finishGesture();
  }

  function startKey(event: KeyboardEvent) {
    if (event.key === 'Escape' && gesture) {
      event.preventDefault();
      resetGesture();
      return;
    }
    if (disabled || !levelKeys.has(event.key) || gesture?.source === 'pointer') return;
    heldKeys.add(event.key);
    gesture ??= {source: 'keyboard', start: targetLevel, level: targetLevel};
  }

  function finishKey(event: KeyboardEvent) {
    if (gesture?.source !== 'keyboard' || !heldKeys.delete(event.key) || heldKeys.size) return;
    finishGesture();
  }

  function finishOnBlur() {
    if (gesture?.source === 'keyboard') finishGesture();
  }

  function cancelOnWindowBlur() {
    resetGesture();
    finishGesture();
  }

  $effect(() => {
    if (gesture && (disabled || gesture.start !== targetLevel)) resetGesture();
  });
</script>

<svelte:window onpointerup={finishPointer} onpointercancel={finishPointer} onblur={cancelOnWindowBlur} />

<fieldset class="level-picker" {disabled}>
  <legend id={id + '-legend'}>Livello del personaggio</legend>
  <div class="level-layout">
    <LevelDie {level} />
    <div class="level-controls">
      <p class="level-value" aria-hidden="true">{level} <span>/ {maximum}</span></p>
      <div class="level-adjustment">
        <button type="button" class="level-nudge" aria-label="Diminuisci il livello" aria-disabled={level === minimum}
          onclick={() => chooseLevel(level - 1)}>−</button>
        <div class="level-range">
          <input type="range" min={minimum} max={maximum} step="1" value={level} bind:this={slider}
            aria-labelledby={id + '-legend'} aria-describedby={id + '-help'} aria-valuetext={`Livello ${level} di ${maximum}`}
            style:--progress={progress} oninput={previewLevel} onpointerdown={startPointer} onkeydown={startKey} onkeyup={finishKey}
            onblur={finishOnBlur} />
          <div class="level-endpoints" aria-hidden="true"><span>{minimum}</span><span>{maximum}</span></div>
        </div>
        <button type="button" class="level-nudge" aria-label="Aumenta il livello" aria-disabled={level === maximum}
          onclick={() => chooseLevel(level + 1)}>+</button>
      </div>
      <p id={id + '-help'} class="campaign-muted">Nella prossima tappa assegnerai i livelli a una o più classi.</p>
    </div>
  </div>
</fieldset>

{#if reducedFrom !== null}
  <p class="campaign-feedback" role="status">Hai rimosso parte della progressione fino al livello {reducedFrom}. Controlla le scelte segnalate nelle tappe successive.</p>
{/if}

<style>
  .level-picker {
    container-type: inline-size;
    min-width: 0;
    margin: 0;
    padding: clamp(.85rem, 3vw, 1.65rem);
    border: 1px solid var(--border);
    border-radius: .7rem;
    background: linear-gradient(125deg, #33283364, transparent 70%), var(--surface);
  }
  legend {
    padding-inline: .35rem;
    color: var(--ink);
    font-weight: 650;
  }
  .level-layout {
    display: grid;
    align-items: center;
    gap: clamp(.4rem, 3cqi, 1.6rem);
  }
  .level-controls {
    display: grid;
    min-width: 0;
    gap: .4rem;
  }
  .level-value {
    margin: 0;
    color: var(--gold);
    font: 3rem/.95 var(--heading);
    font-variant-numeric: lining-nums tabular-nums;
    text-align: center;
  }
  .level-value span {
    color: var(--muted);
    font: 1rem/1 var(--sans);
  }
  .level-adjustment {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: start;
    gap: clamp(.48rem, 2cqi, .9rem);
  }
  .level-range { min-width: 0; }
  .level-range input {
    --thumb: 1.6rem;
    --track: linear-gradient(to right, var(--gold) var(--progress), #655668 var(--progress));
    appearance: none;
    display: block;
    width: 100%;
    min-height: 2.75rem;
    margin: 0;
    background: transparent;
    border-radius: .3rem;
    accent-color: var(--gold);
    cursor: pointer;
    touch-action: pan-y;
    -webkit-tap-highlight-color: transparent;
  }
  .level-range input::-webkit-slider-runnable-track {
    height: .45rem;
    border-radius: 2rem;
    background: var(--track);
  }
  .level-range input::-moz-range-track {
    height: .45rem;
    border-radius: 2rem;
    background: var(--track);
  }
  .level-range input::-webkit-slider-thumb {
    appearance: none;
    width: var(--thumb);
    height: var(--thumb);
    margin-block-start: calc((.45rem - var(--thumb)) / 2);
    border: 2px solid var(--gold);
    border-radius: 50%;
    background: var(--raised);
    box-shadow: inset 0 0 0 4px var(--raised), inset 0 0 0 12px var(--gold), 0 1px 5px #000b;
  }
  .level-range input::-moz-range-thumb {
    box-sizing: border-box;
    width: var(--thumb);
    height: var(--thumb);
    border: 2px solid var(--gold);
    border-radius: 50%;
    background: var(--raised);
    box-shadow: inset 0 0 0 4px var(--raised), inset 0 0 0 12px var(--gold), 0 1px 5px #000b;
  }
  .level-endpoints {
    display: flex;
    justify-content: space-between;
    margin-block-start: .4rem;
    padding-inline: .46rem;
    color: var(--muted);
    font-size: .75rem;
    font-variant-numeric: tabular-nums;
  }
  .level-nudge {
    display: grid;
    place-items: center;
    min-inline-size: 2.75rem;
    min-block-size: 2.75rem;
    padding: 0;
    border: 1px solid color-mix(in srgb, var(--border) 76%, var(--gold));
    border-radius: .55rem;
    background: var(--bg);
    color: var(--gold);
    font: 1.35rem/.9 var(--sans);
  }
  .level-nudge:not(:disabled, [aria-disabled='true']):hover {
    background: var(--raised);
    border-color: var(--gold);
  }
  .level-nudge[aria-disabled='true'], .level-picker:disabled .level-nudge {
    color: var(--muted);
    border-color: var(--border);
    opacity: .7;
  }
  .level-picker:disabled input { opacity: .65; cursor: not-allowed; }
  .level-controls > .campaign-muted {
    margin: .35rem 0 0;
    text-align: center;
  }
  @container (min-width: 38rem) {
    .level-layout { grid-template-columns: minmax(13.5rem, .65fr) minmax(0, 1fr); }
    .level-controls { padding-inline-end: .5rem; }
  }
  @media (forced-colors: active) {
    .level-range input { appearance: auto; }
    .level-range input::-webkit-slider-runnable-track { all: revert; }
    .level-range input::-moz-range-track { all: revert; }
    .level-range input::-webkit-slider-thumb { all: revert; }
    .level-range input::-moz-range-thumb { all: revert; }
    .level-nudge[aria-disabled='true'] { color: GrayText; }
  }
</style>
