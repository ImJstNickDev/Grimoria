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
    <span class="code">{ability.code}</span>
    <strong>{bonus}</strong>
    <span class="score">{ability.score}</span>
  </span>
  <span class="name" aria-hidden="true">{ability.label}</span>
</button>

<style>
  .ability {
    display: grid;
    justify-items: center;
    gap: var(--space-1);
    min-width: 0;
    min-height: var(--control-min);
    padding: var(--space-1) 0;
    border: 0;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--ink);
    cursor: pointer;
  }
  .hex {
    position: relative;
    isolation: isolate;
    display: grid;
    align-content: center;
    justify-items: center;
    gap: .1rem;
    width: min(100%, 5.85rem);
    aspect-ratio: 1;
    color: var(--muted);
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
  .ability:hover path:first-child { stroke: var(--accent-hover); }
  strong, .score { font-variant-numeric: var(--numeric); }
  strong {
    color: var(--ink);
    font-size: clamp(1.875rem, 3vw, 2.125rem);
    font-weight: var(--weight-semibold);
    line-height: .96;
  }
  .code, .score {
    color: var(--muted);
    font-size: clamp(.8125rem, 1.16vw, 1rem);
    line-height: 1;
  }
  .code { color: var(--accent); font-weight: var(--weight-bold); letter-spacing: .1em; }
  .name {
    color: var(--muted);
    font-size: var(--caption-size);
    font-weight: var(--weight-medium);
    line-height: var(--caption-line-height);
    overflow-wrap: anywhere;
  }
  .ability:focus-visible {
    outline: var(--focus-width) solid var(--focus);
    outline-offset: 0;
  }
  @media (forced-colors: active) {
    path { stroke: ButtonText; }
  }
</style>
