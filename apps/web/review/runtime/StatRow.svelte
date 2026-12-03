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
    grid-template-columns: 1rem minmax(0, 1fr) max-content;
    align-items: center;
    gap: var(--space-2);
    width: 100%;
    min-height: calc(var(--density-gap) + 1.375rem);
    padding: var(--space-1) var(--space-2);
    border: 1px solid transparent;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--ink);
    text-align: left;
    cursor: pointer;
  }
  .saving-throw {
    margin-block-end: var(--space-1);
    border-color: var(--border);
    background: var(--stat-wash);
  }
  .stat-row:hover { background: var(--raised); }
  .stat-row:focus-visible {
    position: relative;
    z-index: 1;
    outline: var(--focus-width) solid var(--focus);
    outline-offset: calc(-1 * var(--focus-width));
  }
  .marker {
    position: relative;
    grid-column: 1;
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
  @media (pointer: coarse) { .stat-row { min-height: var(--control-min); } }
  @media (forced-colors: active) {
    .marker { forced-color-adjust: none; border-color: ButtonText; }
    .marker[data-proficiency='half'], .marker[data-proficiency='full'], .marker[data-proficiency='double'] { border-color: ButtonText; }
    .marker[data-proficiency='half']::after, .marker[data-proficiency='full'], .marker[data-proficiency='double']::after { background: ButtonText; }
  }
</style>
