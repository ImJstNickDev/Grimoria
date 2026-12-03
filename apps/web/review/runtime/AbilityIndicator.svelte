<script lang="ts">
  import { modifier, signed, type Ability } from './fixture';

  let { ability, oninspect }: { ability: Ability; oninspect: (title: string) => void } = $props();

  const bonus = $derived(signed(modifier(ability.score)));
</script>

<button type="button" class="ability" onclick={() => oninspect(ability.label)}
  aria-haspopup="dialog" aria-label={`${ability.label}, punteggio ${ability.score}, modificatore ${bonus}`}>
  <span class="name">{ability.label}</span>
  <span class="values"><strong>{bonus}</strong><span class="score">Punteggio <b>{ability.score}</b></span></span>
</button>

<style>
  .ability {
    display: grid;
    justify-items: center;
    width: 100%;
    padding: var(--space-1) var(--space-1) var(--space-2);
    border: 0;
    background: none;
    color: var(--ink);
  }
  .name {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-2);
    width: 100%;
    padding: 3px 4px;
    background: linear-gradient(90deg, transparent, var(--stat-wash),transparent);
    font: clamp(1.12rem, 1.6vw, 1.42rem)/1.12 var(--heading);
  }
  .name::before,.name::after { content: ''; width: min(12%,2rem); height:1px; background:var(--stat-trim); }
  .values { display: flex; flex-direction:column; align-items:center; gap:2px; padding-block-start: 5px; }
  strong { font: var(--weight-medium) 2rem/1.04 var(--sans); color: var(--accent); font-variant-numeric: tabular-nums; }
  .score { color:var(--muted); font:var(--caption-size)/1.2 var(--sans); }
  .score b { color:var(--ink); font-weight:var(--weight-medium); }
  .ability:hover .name { color:var(--accent); }
  .ability:focus-visible { outline-offset:-2px; }
</style>
