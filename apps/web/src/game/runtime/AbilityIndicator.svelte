<script lang="ts">
  import { signed, type CompanionAbility } from './model';

  let { ability, oninspect }: { ability: CompanionAbility; oninspect: (title: string) => void } = $props();

  const bonus = $derived(signed(ability.modifier));
</script>

<button type="button" class="ability" onclick={() => oninspect(ability.label)}
  aria-haspopup="dialog" aria-label={`${ability.label}, punteggio ${ability.score ?? 'non disponibile'}, modificatore ${bonus}`}>
  <svg viewBox="0 0 350 228" fill="none" stroke="currentColor" aria-hidden="true">
    <g stroke-width="2">
      <path d="M42 28H308V172C308 197 288 212 260 214H90C62 212 42 197 42 172Z"/>
      <circle cx="106" cy="120" r="54"/>
      <path d="M170 92H285L309 108V156H170L160 146V102Z"/>
    </g>
    <path stroke-width="1.5" d="M100 170L106 160L112 170 M220 92H246C252 92 256 96 256 102H309"/>
  </svg>
  <span class="name">{ability.label}</span>
  <strong class="mod">{bonus}</strong>
  <span class="score">{ability.score ?? '—'}</span>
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
  .ability > span, .mod { position: absolute; transform: translate(-50%, -50%); }
  .name { top: 21%; left: 50%; font: clamp(1.05rem,7.33cqw,1.8rem)/1.1 var(--heading); }
  .mod, .score { top: 52.63%; }
  .mod, .mod-caption { left: 30.286%; }
  .score, .score-caption { left: 68.286%; }
  .mod { font: var(--weight-semibold) clamp(1.25rem,9.67cqw,2.4rem)/1 var(--sans); }
  .score { font: var(--weight-medium) clamp(1rem,7.67cqw,2rem)/1 var(--sans); }
  .caption { top: 86%; color: var(--muted); font: var(--weight-medium) clamp(.6rem,3.1cqw,.8rem)/1 var(--sans); letter-spacing: .06em; text-transform: uppercase; }
  .ability:hover .name { color: var(--accent); }
  .ability:focus-visible { outline-offset: -6px; }
</style>
