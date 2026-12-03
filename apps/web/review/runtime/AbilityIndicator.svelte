<script lang="ts">
  import { modifier, signed, type Ability } from './fixture';

  let { ability, oninspect }: { ability: Ability; oninspect: (title: string) => void } = $props();
  const bonus = $derived(signed(modifier(ability.score)));
</script>

<button type="button" class="ability" onclick={() => oninspect(ability.label)}
  aria-label={`${ability.label}, punteggio ${ability.score}, modificatore ${bonus}`}>
  <span class="hex" aria-hidden="true">
    <svg viewBox="0 0 100 100" focusable="false">
      <path d="M50 4L91 27V73L50 96L9 73V27Z" />
      <path d="M50 12L84 31V69L50 88L16 69V31Z" />
    </svg>
    <strong>{bonus}</strong>
    <span class="score">{ability.score}</span>
  </span>
  <span class="name">{ability.label}</span>
</button>

<style>
  .ability {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    width: 100%;
    min-height: var(--control-min);
    padding: var(--space-1) var(--space-2) var(--space-1) 0;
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
    align-content: center;
    justify-items: center;
    gap: .125rem;
    flex: none;
    width: 3.25rem;
    aspect-ratio: 1;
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
    fill: var(--surface);
    stroke: color-mix(in srgb, var(--accent) 60%, var(--border-strong));
  }
  path:last-child { fill: none; stroke: color-mix(in srgb, var(--accent) 23%, var(--border)); }
  .ability:hover { background: var(--surface); }
  .ability:hover path:first-child { stroke: var(--accent-hover); }
  strong, .score { font-variant-numeric: var(--numeric); }
  strong {
    font-size: 1.125rem;
    font-weight: var(--weight-semibold);
    line-height: .96;
  }
  .score {
    color: var(--muted);
    font-size: .6875rem;
    line-height: 1;
  }
  .name {
    color: var(--ink);
    font: var(--weight-regular) var(--subsection-size) / var(--subsection-line-height) var(--heading);
    overflow-wrap: anywhere;
  }
  .ability:focus-visible {
    outline: var(--focus-width) solid var(--focus);
    outline-offset: calc(-1 * var(--focus-width));
  }
  @media (width < 62rem) {
    .ability { padding-block: 0; }
    .hex { width: 3rem; }
  }
  @media (forced-colors: active) {
    .hex { forced-color-adjust: none; color: ButtonText; }
    path:first-child { fill: ButtonFace; }
    path:first-child, .ability:hover path:first-child { stroke: ButtonText; }
    path:last-child { stroke: ButtonText; }
    .score { color: ButtonText; }
  }
</style>
