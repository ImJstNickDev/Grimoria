<script lang="ts">
  import Icon, { type IconName } from '../../src/ui/Icon.svelte';
  import { recoveries, resourcePools, type Recovery } from './fixture';

  let { oninspect, balances }: {
    oninspect: (title: string) => void;
    balances?: Record<string, number>;
  } = $props();

  type Pool = { name: string; current: number; max: number };

  function withBalance<T extends Pool>(pool: T): Omit<T, 'current'> & { current: number } {
    return { ...pool, current: balances?.[pool.name] ?? pool.current };
  }

  const wildShape = $derived(withBalance(resourcePools.wildShape));
  const hitDice = $derived(withBalance(resourcePools.hitDice));
  const slots = $derived(resourcePools.slots.map(withBalance));
</script>

{#snippet counters(pool: Pool, icon: IconName)}
  <span class="symbols" aria-hidden="true">
    {#each Array(pool.max) as _, index}
      <span class:available={index < pool.current}>
        <Icon name={icon} size={19} filled={index < pool.current} />
      </span>
    {/each}
  </span>
  <span class="quantity" aria-hidden="true">
    <strong>{pool.current}</strong><span>{' / '}{pool.max}</span>
  </span>
{/snippet}

{#snippet recovery(icon: IconName, rest: Recovery)}
  <button type="button" class="recovery" onclick={() => oninspect(rest.title)}
    aria-label={`${rest.title}. ${rest.summary}`}>
    <Icon name={icon} size={16} />
    <span class="recovery-tooltip" aria-hidden="true">{rest.title}<small>{rest.summary}</small></span>
  </button>
{/snippet}

<section aria-labelledby="runtime-resources-heading">
  <h2 id="runtime-resources-heading">Risorse</h2>

  <div class="resource">
    <button type="button" class="pool" onclick={() => oninspect(wildShape.name)}
      aria-label={`${wildShape.name}, ${wildShape.current} di ${wildShape.max} usi disponibili`}>
      <span class="pool-name">{wildShape.name}</span>
      {@render counters(wildShape, 'wild-shape')}
    </button>
    <div class="recovery-list">
      {@render recovery('rest-short', recoveries.wildShapeShort)}
      {@render recovery('rest-long', recoveries.wildShapeLong)}
    </div>
  </div>

  <div class="resource">
    <button type="button" class="pool" onclick={() => oninspect(hitDice.name)}
      aria-label={`${hitDice.name}, ${hitDice.current} di ${hitDice.max} dadi a otto facce disponibili`}>
      <span class="pool-name">{hitDice.name} <span class="faces">{hitDice.faces}</span></span>
      {@render counters(hitDice, 'hit-die-d8')}
    </button>
    <div class="recovery-list">
      {@render recovery('rest-long', recoveries.hitDiceLong)}
    </div>
  </div>

  <div class="resource spells">
    <h3>Slot incantesimo</h3>
    {#each slots as pool (pool.name)}
      <button type="button" class="pool slot" onclick={() => oninspect(pool.name)}
        aria-label={`${pool.name}, ${pool.current} di ${pool.max} disponibili`}>
        <span class="pool-name">Livello {pool.level}</span>
        {@render counters(pool, 'slot-diamond')}
      </button>
    {/each}
    <div class="recovery-list">
      {@render recovery('rest-long', recoveries.slotsLong)}
    </div>
  </div>
</section>

<style>
  h2, h3 { margin: 0; font: var(--weight-regular) var(--subsection-size) / var(--subsection-line-height) var(--heading); }
  h2 {
    padding-block-end: var(--space-2);
    border-bottom: 1px solid var(--border);
    font-size: var(--runtime-section-size);
    line-height: var(--section-line-height);
  }
  h3 { margin-bottom: var(--space-1); }
  .resource {
    padding-block: var(--density-padding);
    border-bottom: 1px solid var(--border);
  }
  .pool {
    display: grid;
    grid-template-columns: minmax(0, 1fr) max-content max-content;
    align-items: center;
    gap: var(--space-2);
    width: 100%;
    min-height: 2rem;
    padding: var(--space-1);
    border: 0;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--ink);
    text-align: left;
    cursor: pointer;
  }
  .pool:hover { background: var(--surface); }
  .pool:focus-visible { outline: var(--focus-width) solid var(--focus); outline-offset: 0; }
  .pool-name { font-size: var(--control-size); font-weight: var(--weight-semibold); }
  .slot .pool-name { font-weight: var(--weight-regular); }
  .faces { color: var(--muted); font-size: var(--caption-size); font-weight: var(--weight-medium); }
  .symbols { display: flex; flex-wrap: wrap; align-items: center; gap: .13rem; }
  .symbols span { display: flex; color: var(--border-strong); }
  .symbols .available { color: var(--accent); }
  .spells .symbols .available { color: var(--magic); }
  .quantity {
    min-width: 2.5rem;
    color: var(--muted);
    font-variant-numeric: var(--numeric);
    font-size: var(--caption-size);
    text-align: right;
    white-space: nowrap;
  }
  .quantity strong { color: var(--ink); font-size: var(--body-size); font-weight: var(--weight-semibold); }
  .recovery-list {
    display: flex;
    gap: var(--space-1);
    margin-block-start: var(--space-1);
    padding-inline: var(--space-1);
  }
  .recovery {
    position: relative;
    display: inline-grid;
    place-items: center;
    width: 2rem;
    height: 2rem;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--muted);
    cursor: pointer;
  }
  .recovery:focus-visible {
    outline: var(--focus-width) solid var(--focus);
    outline-offset: 0;
  }
  .recovery:hover { border-color: var(--border-strong); color: var(--ink); }
  .recovery-tooltip {
    position: absolute;
    z-index: 1;
    top: calc(100% + var(--space-1));
    inset-inline-start: -1px;
    display: none;
    width: 11.75rem;
    padding: var(--space-2);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-control);
    background: var(--raised);
    color: var(--ink);
    box-shadow: var(--shadow);
    font-size: var(--caption-size);
    font-weight: var(--weight-semibold);
    line-height: var(--caption-line-height);
    text-align: left;
    pointer-events: none;
  }
  .recovery-tooltip small { display: block; color: var(--muted); font: inherit; font-weight: var(--weight-regular); }
  .recovery:focus-visible .recovery-tooltip { display: block; }
  @media (hover: hover) { .recovery:hover .recovery-tooltip { display: block; } }
  @media (pointer: coarse) {
    .pool { min-height: var(--control-min); }
    .recovery { width: var(--control-min); height: var(--control-min); }
  }
  @media (max-width: 24rem) {
    .pool { gap: var(--space-1); }
    .symbols { gap: 1px; }
    .symbols :global(svg) { width: .975rem; height: .975rem; }
  }
  @media (forced-colors: active) {
    .symbols span { color: GrayText; }
    .symbols .available, .spells .symbols .available { color: ButtonText; }
  }
</style>
