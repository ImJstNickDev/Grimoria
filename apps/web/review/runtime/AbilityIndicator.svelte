<script lang="ts">
  import { modifier, signed, type Ability } from './fixture';

  let { ability, oninspect }: { ability: Ability; oninspect: (title: string) => void } = $props();

  const bonus = $derived(signed(modifier(ability.score)));
</script>

<button type="button" class="ability" onclick={() => oninspect(ability.label)}
  aria-haspopup="dialog" aria-label={`${ability.label}, punteggio ${ability.score}, modificatore ${bonus}`}>
  <svg class="emblem" viewBox="0 0 52 64" fill="none" aria-hidden="true">
    <path class="field" d="M26 2C31 7 39 9 48 10V36C48 46 39 53 26 62C13 53 4 46 4 36V10C13 9 21 7 26 2Z"/>
    <path class="engraving" d="M9 15Q19 13 26 8Q33 13 43 15M9 34V36Q9 45 26 56Q43 45 43 36V34"/>
    <g class="device" transform="translate(9 14)">
      {#if ability.code === 'FOR'}
        <!-- A drawn sword with a swept crossguard. -->
        <path d="M17 1L20 7L18.5 22H15.5L14 7ZM17 6V19M8 24Q12 20 17 22Q22 20 26 24M17 23V29M14 30H20"/>
      {:else if ability.code === 'COS'}
        <path d="M17 3Q22 7 28 7V14Q28 22 17 29Q6 22 6 14V7Q12 7 17 3ZM17 8V23M11 13H23"/>
      {:else if ability.code === 'DES'}
        <path d="M6 28L24 7M9 23Q7 7 29 3Q29 19 14 23ZM13 19L13 13M18 15L23 14M21 11V8"/>
      {:else if ability.code === 'INT'}
        <path d="M3 8Q10 5 17 10Q24 5 31 8V25Q24 22 17 27Q10 22 3 25ZM17 10V26M7 12Q11 11 14 14M7 17Q11 16 14 19M21 14Q24 11 27 12M21 19Q24 16 27 17"/>
      {:else if ability.code === 'SAG'}
        <path d="M2 17Q17 0 32 17Q17 33 2 17ZM17 3V7M6 6L9 10M28 6L25 10"/><circle cx="17" cy="17" r="5"/>
      {:else}
        <path d="M8 4Q13 4 10 11Q4 19 11 24Q17 29 23 24Q30 19 24 11Q21 4 26 4M10 10Q17 13 24 10M14 12V24M20 12V24M17 12V26M17 26V30M12 30H22"/>
      {/if}
    </g>
    <path class="gem" d="M26 46L28 49L26 52L24 49Z"/>
  </svg>
  <span class="identity"><span class="name">{ability.label}</span><span class="score">Punteggio <b>{ability.score}</b></span></span>
  <strong class="modifier">{bonus}</strong>
</button>

<style>
  .ability {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: clamp(.35rem, 1cqi, .75rem);
    width: 100%;
    padding: var(--space-2) var(--space-1);
    border: 0;
    background: none;
    color: var(--ink);
    text-align: start;
  }
  .emblem { width: clamp(2rem, 5cqi, 3rem); color: var(--accent); }
  .field { fill: color-mix(in srgb, currentColor 7%, transparent); stroke: currentColor; stroke-width: 1.1; }
  .engraving { stroke: currentColor; opacity: .48; stroke-width: .8; }
  .device { stroke: currentColor; stroke-width: 1.7; stroke-linecap: round; stroke-linejoin: round; }
  .gem { fill: currentColor; }
  .identity { display: grid; gap: var(--space-1); }
  .name { font: clamp(1.05rem, 2.4cqi, 1.55rem)/1.12 var(--heading); }
  .score { color: var(--muted); font: var(--caption-size)/1.2 var(--sans); }
  .score b { color: var(--ink); font-weight: var(--weight-medium); }
  .modifier { color: var(--accent); font: var(--weight-medium) clamp(1.7rem, 3.8cqi, 2.35rem)/1 var(--sans); font-variant-numeric: tabular-nums; }
  .ability:hover .name { color: var(--accent); }
  .ability:focus-visible { outline-offset: -2px; }
</style>
