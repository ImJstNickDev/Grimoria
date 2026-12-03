<script lang="ts">
  import Icon from '../../src/ui/Icon.svelte';
  import { modifier, signed, type Ability } from './fixture';

  let { ability, oninspect }: { ability: Ability; oninspect: (title: string) => void } = $props();

  const bonus = $derived(signed(modifier(ability.score)));
</script>

<button type="button" class="ability" onclick={() => oninspect(ability.label)}
  aria-haspopup="dialog" aria-label={`${ability.label}, punteggio ${ability.score}, modificatore ${bonus}`}>
  <span class="hex" aria-hidden="true">
    <svg viewBox="0 0 100 100" focusable="false">
      <path d="M50 4L91 27V73L50 96L9 73V27Z" />
      <path d="M50 11L85 31V69L50 89L15 69V31Z" />
    </svg>
    <strong>{bonus}</strong>
  </span>
  <span class="ability-caption">
    <span class="name">{ability.label}</span>
    <span class="score">Punteggio <b>{ability.score}</b></span>
  </span>
  <span class="ability-arrow" aria-hidden="true"><Icon name="chevron-right" size={16} /></span>
</button>

<style>
  .ability {
    display: grid;
    grid-template-columns: max-content minmax(0, 1fr) max-content;
    align-items: center;
    gap: var(--density-gap);
    width: 100%;
    min-height: var(--control-min);
    padding: 0 var(--space-2) 0 0;
    border: 0;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--ink);
    text-align: left;
    cursor: pointer;
  }
  .hex {
    position: relative;
    isolation: isolate;
    display: grid;
    place-items: center;
    width: calc(3rem + var(--density-gap));
    aspect-ratio: 1;
    color: var(--accent);
  }
  svg {
    position: absolute;
    z-index: -1;
    inset: 0;
    width: 100%;
    height: 100%;
  }
  path { vector-effect: non-scaling-stroke; }
  path:first-child {
    fill: var(--stat-wash);
    stroke: color-mix(in srgb, var(--accent) 65%, var(--border));
  }
  path:last-child {
    fill: none;
    stroke: var(--stat-trim);
  }
  .ability:hover { background: var(--stat-wash); }
  .ability:hover path:first-child { stroke: var(--accent-hover); }
  strong, .score { font-family: var(--sans); font-variant-numeric: var(--numeric); }
  @container ability-card (max-width: 14.5rem) {
    .ability { grid-template-columns: max-content minmax(0, 1fr); gap: var(--space-2); padding-inline-end: 0; }
    .ability-arrow { display: none; }
  }
  strong {
    font-size: 1.4375rem;
    font-weight: var(--weight-semibold);
    line-height: 1;
  }
  .ability-caption {
    display: grid;
    gap: var(--space-1);
    min-width: 0;
  }
  .name {
    color: var(--ink);
    font: var(--weight-regular) var(--subsection-size) / var(--subsection-line-height) var(--heading);
    overflow-wrap: anywhere;
  }
  .score {
    color: var(--muted);
    font: var(--weight-regular) var(--caption-size) / var(--caption-line-height) var(--sans);
  }
  .score b {
    color: var(--ink);
    font-weight: var(--weight-semibold);
  }
  .ability-arrow {
    align-items: center;
    color: var(--muted);
  }
  .ability:focus-visible {
    outline: var(--focus-width) solid var(--focus);
    outline-offset: calc(-1 * var(--focus-width));
  }
  @media (forced-colors: active) {
    .hex { forced-color-adjust: none; color: ButtonText; }
    path:first-child { fill: ButtonFace; }
    path:first-child, .ability:hover path:first-child { stroke: ButtonText; }
    path:last-child { stroke: ButtonText; }
  }
</style>
