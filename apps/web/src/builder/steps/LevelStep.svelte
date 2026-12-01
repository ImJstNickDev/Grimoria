<script lang="ts">
  import type { StepProps } from '../step-types';

  let {input, disabled, targetLevel, onTargetLevel}: Pick<StepProps, 'input' | 'disabled'> & {
    targetLevel: number;
    onTargetLevel: (level: number) => void;
  } = $props();

  const id = $props.id();
  const levels = Array.from({length: 20}, (_, index) => index + 1);
  let reducedFrom = $state<number | null>(null);

  function chooseLevel(level: number) {
    const removesLevels = input.classes.length > level
      || Object.keys(input.hpRolls ?? {}).some(rolledLevel => Number(rolledLevel) > level);
    if (removesLevels) reducedFrom = reducedFrom ?? targetLevel;
    onTargetLevel(level);
  }
</script>

<fieldset class="level-picker" {disabled} aria-describedby={id + '-help'}>
  <legend class="level-legend">Livello del personaggio</legend>
  <p id={id + '-help'} class="campaign-muted">Nella prossima tappa assegnerai i livelli a una o più classi.</p>
  <div class="level-grid">
    {#each levels as level (level)}
      <label class="level-option">
        <input type="radio" name={id} value={level} checked={targetLevel === level}
          onchange={() => chooseLevel(level)} />
        <span class="level-number">{level}<span class="level-check" aria-hidden="true">✓</span></span>
      </label>
    {/each}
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
    padding: clamp(.85rem, 3vw, 1.4rem);
    border: 1px solid var(--border);
    border-radius: .7rem;
    background: var(--surface);
  }
  .level-legend {
    padding-inline: .35rem;
    color: var(--ink);
    font-weight: 650;
  }
  .level-picker p {
    margin: 0 0 1rem;
  }
  .level-grid {
    display: grid;
    grid-template-columns: repeat(5, minmax(0, 1fr));
    gap: clamp(.35rem, 1.4vw, .65rem);
  }
  .level-option {
    display: grid;
    position: relative;
    min-width: 0;
  }
  .level-option input {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    margin: 0;
    opacity: 0;
    cursor: pointer;
    -webkit-tap-highlight-color: transparent;
  }
  .level-number {
    display: grid;
    place-items: center;
    min-height: 3rem;
    padding: .3rem .1rem;
    border: 1px solid var(--border);
    border-radius: .45rem;
    background: var(--bg);
    font: 1.65rem/1 var(--heading);
    font-variant-numeric: tabular-nums;
    pointer-events: none;
  }
  .level-check {
    position: absolute;
    inset-block-start: .2rem;
    inset-inline-end: .3rem;
    visibility: hidden;
    font: 700 .7rem/1 var(--sans);
  }
  .level-option input:checked + .level-number .level-check {
    visibility: visible;
  }
  @media (hover: hover) {
    .level-option input:not(:disabled):hover + .level-number {
      border-color: var(--gold);
      background: var(--raised);
    }
  }
  .level-option input:checked + .level-number,
  .level-option input:checked:hover + .level-number {
    border-color: var(--gold);
    background: var(--gold);
    color: var(--bg);
  }
  .level-option input:focus-visible + .level-number {
    outline: 2px solid var(--focus);
    outline-offset: 2px;
  }
  .level-option input:disabled {
    cursor: not-allowed;
  }
  .level-picker:disabled .level-number {
    opacity: .7;
  }
  @container (min-width: 36rem) {
    .level-grid {
      grid-template-columns: repeat(10, minmax(0, 1fr));
    }
    .level-number {
      min-height: 3.8rem;
      font-size: 2rem;
    }
  }
  @media (forced-colors: active) {
    .level-option input:checked + .level-number,
    .level-option input:checked:hover + .level-number {
      forced-color-adjust: none;
      border-color: Highlight;
      background: Highlight;
      color: HighlightText;
    }
    .level-option input:focus-visible + .level-number {
      outline-color: Highlight;
    }
  }
</style>
