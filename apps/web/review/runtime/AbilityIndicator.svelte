<script lang="ts">
  import { modifier, signed, type Ability } from './fixture';

  let { ability, oninspect }: { ability: Ability; oninspect: (title: string) => void } = $props();

  const bonus = $derived(signed(modifier(ability.score)));
</script>

<button type="button" class="ability" onclick={() => oninspect(ability.label)}
  aria-haspopup="dialog" aria-label={`${ability.label}, punteggio ${ability.score}, modificatore ${bonus}`}>
  <svg viewBox="0 0 300 145" fill="none" stroke="currentColor" aria-hidden="true">
    <g transform="translate(98 89)">
      <path class="plate" d="M-12 -29L19 -24L31 -2L20 26L-8 29L-29 12L-27 -11Z"/>
      <path class="fine" d="M-16 -28L-10 -21H10L16 -28M-30 -14L-23 -10V10L-30 14M30 -14L23 -10V10L30 14M-16 28L-10 21H10L16 28"/>
    </g>
    <g transform="translate(202 89)">
      <path stroke-width="1.1" stroke-opacity=".88" d="M-24 -19H24L30 -10V10L24 19H-24L-30 10V-10Z"/>
      <path class="fine" d="M-20 -14H20M-20 14H20"/>
    </g>
    <path stroke-width=".9" stroke-opacity=".65" d="M36 139H264"/>
    <path class="jewel" d="M150 135.2L152.66 139L150 142.8L147.34 139Z"/>
  </svg>
  <span class="name">{ability.label}</span>
  <strong class="mod">{bonus}</strong>
  <span class="score">{ability.score}</span>
  <span class="caption mod-caption">Modificatore</span>
  <span class="caption score-caption">Punteggio</span>
</button>

<style>
  .ability {
    position: relative; display: block; width: 100%; padding: 0;
    border: 0; background: none; color: var(--ink); text-align: center;
    font-variant-numeric: tabular-nums;
  }
  svg { display: block; width: 100%; height: auto; color: var(--gold); pointer-events: none; stroke-linecap: round; stroke-linejoin: round; }
  .plate { fill: var(--surface); fill-opacity: .78; stroke-width: 1.15; }
  .fine { stroke-width: .8; stroke-opacity: .55; }
  .jewel { fill: var(--gold); fill-opacity: .82; stroke-width: .85; }
  .ability > span, .mod { position: absolute; transform: translate(-50%, -50%); }
  .name { top: 28%; left: 50%; font: clamp(1.05rem,7.33cqw,1.8rem)/1.1 var(--heading); }
  .mod, .score { top: 61.3793%; }
  .mod, .mod-caption { left: 32.6667%; }
  .score, .score-caption { left: 67.3333%; }
  .mod { font: var(--weight-semibold) clamp(1.25rem,9.67cqw,2.4rem)/1 var(--sans); }
  .score { font: var(--weight-medium) clamp(1rem,7.67cqw,2rem)/1 var(--sans); }
  .caption { top: 87%; color: var(--muted); font: var(--weight-medium) clamp(.6rem,3.1cqw,.8rem)/1 var(--sans); letter-spacing: .06em; text-transform: uppercase; }
  .ability:hover .name { color: var(--accent); }
  .ability:focus-visible { outline-offset: -6px; }
</style>
