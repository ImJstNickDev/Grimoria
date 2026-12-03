<script lang="ts">
  import Icon from '../../src/ui/Icon.svelte';
  import PoolCounter from './PoolCounter.svelte';
  import { capabilityGroups, capabilityPools, poolBalance, restNames, type Rest } from './capabilities';

  let { multiclass, many, balances, oninspect, onrest }: {
    multiclass: boolean;
    many: boolean;
    balances: Record<string, number>;
    oninspect: (title: string) => void;
    onrest: (rest: Rest) => void;
  } = $props();

  const groups = $derived(capabilityGroups(multiclass, many));
  const pools = $derived(capabilityPools(multiclass, many));
  const rests: Rest[] = ['short', 'long'];
</script>

<section class="resources" aria-labelledby="runtime-resources-heading">
  <header>
    <h2 id="runtime-resources-heading" tabindex="-1">Risorse</h2>
    <div class="rest-shortcuts" aria-label="Consulta i recuperi">
      {#each rests as rest}
        <button type="button" class="rest-shortcut" onclick={() => onrest(rest)}>
          <Icon name={rest === 'short' ? 'rest-short' : 'rest-long'} size={17} />
          <span>{restNames[rest]}</span>
        </button>
      {/each}
    </div>
  </header>
  <div class="groups">
    {#each groups as group (group.label)}
      <section class="group" aria-label={group.label}>
        <h3>{group.label}</h3>
        <ul>
          {#each group.entries as entry (entry.name)}
            {@const pool = pools.find(pool => pool.name === entry.name)}
            <li class="entry" class:metered={!!pool}>
              <button type="button" aria-haspopup="dialog" class="entry-button" onclick={() => oninspect(entry.name)}>
                <span class="entry-icon"><Icon name={entry.icon} size={19} /></span>
                <span class="entry-content">
                  <span class="entry-name">{entry.name}</span>
                  <span class="entry-source">{entry.source}</span>
                  <span class="entry-summary">{entry.summary}</span>
                </span>
                <span class="entry-chevron"><Icon name="chevron-right" size={15} /></span>
                {#if pool}
                  <span class="entry-pool"><PoolCounter {pool} current={poolBalance(pool, balances)} icon={entry.icon} /></span>
                {/if}
              </button>
              {#if pool?.rest.length}
                <span class="rest-icons" role="img" aria-label={`Recupero · ${pool.rest.map(rest => restNames[rest]).join(' e ')}`}>
                  {#each pool.rest as rest}
                    <span title={restNames[rest]}><Icon name={rest === 'short' ? 'rest-short' : 'rest-long'} size={15} /></span>
                  {/each}
                </span>
              {/if}
            </li>
          {/each}
        </ul>
      </section>
    {/each}
  </div>
</section>

<style>
  .resources header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2) var(--space-3);
    flex-wrap: wrap;
    padding-block-end: var(--space-3);
    border-block-end: 1px solid var(--border);
  }
  h2 { margin: 0; font: var(--weight-regular) var(--runtime-section-size, 1.625rem) / var(--section-line-height) var(--heading); }
  .rest-shortcuts { display: flex; flex-wrap: wrap; gap: var(--space-1); }
  .rest-shortcut {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-1);
    min-height: 2rem;
    padding-inline: var(--space-2);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--muted);
    white-space: nowrap;
    font: var(--weight-medium) var(--caption-size) / var(--caption-line-height) var(--sans);
  }
  .rest-shortcut :global(svg) { color: var(--accent); }
  .rest-shortcut:hover { background: var(--surface); color: var(--ink); }
  .group { padding-block-start: var(--space-4); min-width: 0; }
  .group h3 { margin: 0 0 var(--space-2); color: var(--muted); font-size: var(--label-size); font-weight: var(--weight-semibold); }
  ul { list-style: none; padding: 0; margin: 0; }
  .entry { position: relative; border-block-end: 1px solid var(--border); }
  .entry-button {
    display: grid;
    grid-template-columns: 1.55rem minmax(0, 1fr) auto;
    align-items: start;
    gap: var(--space-1) var(--space-2);
    width: 100%;
    min-height: var(--control-min);
    padding: var(--space-2) var(--space-2);
    border: 0;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--ink);
    text-align: left;
  }
  .entry-button:hover { background: var(--surface); }
  .entry-button:focus-visible { outline-offset: -2px; }
  .entry-icon { display: grid; place-items: center; width: 1.55rem; min-height: 1.55rem; color: var(--accent); }
  .entry-content { display: grid; min-width: 0; gap: .12rem; }
  .entry-name { font: var(--weight-regular) 1.08rem / 1.15 var(--heading); }
  .entry-summary { font-size: var(--control-size); }
  .entry-source { order: 2; }
  .entry-source, .entry-chevron { color: var(--muted); font-size: var(--caption-size); }
  .metered { margin-block: var(--space-1); border: 0; }
  .metered .entry-button {
    grid-template-columns: 2rem minmax(0, 1fr) auto;
    gap: var(--space-1) var(--space-2);
    padding: var(--density-padding) var(--space-3);
    border-radius: var(--radius-panel);
    border: 1px solid var(--border);
    border-inline-start: 2px solid color-mix(in srgb, var(--accent) 56%, var(--border));
    background: var(--surface);
  }
  .metered .entry-button:hover { background: var(--raised); border-color: var(--border-strong); }
  .metered .entry-icon { width: 2rem; height: 2rem; background: color-mix(in srgb, var(--accent) 12%, transparent); border-radius: 50%; }
  .metered .entry-name { font-size: 1.15rem; padding-inline-end: 2.45rem; }
  .metered .entry-chevron { align-self: start; }
  .entry-pool { grid-column: 2 / span 2; display: flex; align-items: center; min-height: 22px; }
  .rest-icons {
    position: absolute;
    inset: calc(var(--density-padding) + 2px) calc(var(--space-3) + 1.35rem) auto auto;
    display: flex;
    align-items: center;
    gap: .18rem;
    color: var(--muted);
  }
  .rest-icons span { display: flex; }
  @media (pointer: coarse) {
    .rest-shortcut { min-height: var(--control-min); }
  }
</style>
