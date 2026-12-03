<script lang="ts">
  import ConstellationStar from './ConstellationStar.svelte';
  import { modifier, signed, type Ability } from './fixture';

  let { ability, oninspect }: { ability: Ability; oninspect: (title: string) => void } = $props();

  const bonus = $derived(signed(modifier(ability.score)));
</script>

<button type="button" class="ability" onclick={() => oninspect(ability.label)}
  aria-haspopup="dialog" aria-label={`${ability.label}, punteggio ${ability.score}, modificatore ${bonus}`}>
  <svg viewBox="0 0 300 145" fill="none" stroke="currentColor" aria-hidden="true">
    <g transform="translate(98 89)">
      <circle class="fine" r="26"/>
      <path class="plate" d="M-2 -27A27 27 0 1 0 -2 27A23 27 0 0 1 -2 -27Z"/>
      <ConstellationStar x={22} y={-18} radius={5}/>
    </g>
    <g transform="translate(202 89)">
      <path stroke-width="1.1" stroke-opacity=".88" d="M-25 -17Q0 -24 25 -17V17Q0 24 -25 17Z"/>
      <path class="fine" d="M-21 -12H21M-21 12H21"/>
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
