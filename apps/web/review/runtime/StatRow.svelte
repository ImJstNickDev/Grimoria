<script lang="ts">
  import { checkTotal, proficiencyLabels, signed, type CheckStat } from './fixture';

  let {
    stat, savingThrow = false, oninspect,
  }: {
    stat: CheckStat;
    savingThrow?: boolean;
    oninspect: (title: string) => void;
  } = $props();

  const proficiency = $derived(stat.proficiency ?? 'none');
  const total = $derived(signed(checkTotal(stat)));
</script>

<button type="button" class="stat-row" class:saving-throw={savingThrow} onclick={() => oninspect(stat.name)}
  aria-haspopup="dialog" aria-label={`${stat.name}, ${total}, ${proficiencyLabels[proficiency]}`}>
  <span class="marker" data-proficiency={proficiency} title={proficiencyLabels[proficiency]} aria-hidden="true"></span>
  <span class="name">{savingThrow ? 'Tiro salvezza' : stat.name}</span>
  <strong>{total}</strong>
</button>

<style>
  .stat-row {
    display: grid;
    grid-template-columns: 1rem clamp(.35rem, 5cqw, 1.5rem) minmax(0, 1fr) max-content;
    align-items: center;
    gap: var(--space-2);
    width: 100%;
    min-height: var(--control-min);
    padding: var(--space-1) var(--space-2);
    border: 0;
    border-block-end: 1px solid color-mix(in srgb, var(--border) 65%, transparent);
    background: transparent;
    color: var(--ink);
    text-align: left;
    cursor: pointer;
  }
  .stat-row::before {
    content: "";
    grid-area: 1 / 2;
    border-block-start: 1px solid var(--stat-trim);
  }
  .saving-throw {
    border-block-end-color: var(--stat-trim);
    background: linear-gradient(90deg, var(--stat-wash), transparent);
  }
  .stat-row:last-child:not(.saving-throw) { border-block-end-color: transparent; }
  .stat-row:hover { background: var(--raised); }
  .stat-row:focus-visible {
    position: relative;
    z-index: 1;
    outline: var(--focus-width) solid var(--focus);
    outline-offset: calc(-1 * var(--focus-width));
  }
  .marker {
    position: relative;
    grid-area: 1 / 1;
    justify-self: center;
    width: .65rem;
    height: .65rem;
    border: 1px solid var(--border-strong);
    border-radius: 50%;
  }
  .marker[data-proficiency='half'], .marker[data-proficiency='full'], .marker[data-proficiency='double'] {
    border-color: var(--accent);
  }
  .marker[data-proficiency='half']::after,
  .marker[data-proficiency='full'] {
    background: var(--accent);
  }
  .marker[data-proficiency='half']::after, .marker[data-proficiency='double']::after {
    position: absolute;
    content: '';
  }
  .marker[data-proficiency='half']::after { inset: 0 50% 0 0; border-radius: .65rem 0 0 .65rem; }
  .marker[data-proficiency='double'] {
    width: .88rem;
    height: .88rem;
  }
  .marker[data-proficiency='double']::after {
    inset: 3px;
    border-radius: inherit;
    background: var(--accent);
  }
  .name {
    font: var(--weight-regular) var(--control-size) / var(--control-line-height) var(--sans);
    overflow-wrap: anywhere;
  }
  .saving-throw .name { font-weight: var(--weight-semibold); }
  strong {
    min-width: 2rem;
    color: var(--ink);
    font-size: var(--body-size);
    font-weight: var(--weight-semibold);
    font-variant-numeric: var(--numeric);
    line-height: var(--control-line-height);
    text-align: right;
  }
  .saving-throw strong { color: var(--accent); }
  @media (forced-colors: active) {
    .saving-throw { border-block-end-color: ButtonText; }
    .marker { forced-color-adjust: none; border-color: ButtonText; }
    .marker[data-proficiency='half'], .marker[data-proficiency='full'], .marker[data-proficiency='double'] { border-color: ButtonText; }
    .marker[data-proficiency='half']::after, .marker[data-proficiency='full'], .marker[data-proficiency='double']::after { background: ButtonText; }
  }
</style>
