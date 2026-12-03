<script lang="ts">
  import Icon from '../../src/ui/Icon.svelte';
  import FavoriteToggle from './FavoriteToggle.svelte';
  import PoolCounter from './PoolCounter.svelte';
  import { capabilityGroups, capabilityPools, poolBalance, restNames, type Rest } from './capabilities';
  import { findAttackFavorite } from './favorites';

  let { multiclass, many, balances, favoriteIds, oninspect, onrest, ontogglefavorite }: {
    multiclass: boolean;
    many: boolean;
    balances: Record<string, number>;
    favoriteIds: readonly string[];
    oninspect: (title: string) => void;
    onrest: (rest: Rest) => void;
    ontogglefavorite: (id: string, opener: HTMLButtonElement) => void;
  } = $props();

  const groups = $derived(capabilityGroups(multiclass, many));
  const pools = $derived(capabilityPools(multiclass, many));
  const rests: Rest[] = ['short', 'long'];
  const tracked = $derived(groups.flatMap(group => group.entries).flatMap(entry => {
    const pool = pools.find(pool => pool.name === entry.name);
    return pool ? [{ entry, pool }] : [];
  }));
  const otherGroups = $derived(groups.map(group => ({
    ...group, entries: group.entries.filter(entry => !tracked.some(item => item.entry.name === entry.name)),
  })).filter(group => group.entries.length));
</script>

<section class="resources" aria-labelledby="runtime-resources-heading">
  <header>
    <h2 id="runtime-resources-heading" tabindex="-1">Risorse</h2>
    <div class="rest-shortcuts" aria-label="Consulta i recuperi">
      {#each rests as rest (rest)}
        <button type="button" class="rest-shortcut" onclick={() => onrest(rest)}>
          <Icon name={rest === 'short' ? 'rest-short' : 'rest-long'} size={17} />
          <span>{restNames[rest]}</span>
        </button>
      {/each}
    </div>
  </header>
  <section class="tracked-section" aria-labelledby="tracked-heading">
    <h3 id="tracked-heading">Usi disponibili</h3>
    <ul class="tracked-grid">
      {#each tracked as { entry, pool } (entry.name)}
        <li class="tracked-card">
          <button type="button" aria-haspopup="dialog" class="card-button" onclick={() => oninspect(entry.name)}>
            <span class="card-icon"><Icon name={entry.icon} size={19} /></span>
            <span class="card-heading"><span class="entry-name">{entry.name}</span><small>{entry.source}</small></span>
            <span class="chevron"><Icon name="chevron-right" size={15} /></span>
            <span class="entry-summary">{entry.summary}</span>
            <span class="entry-pool"><PoolCounter {pool} current={poolBalance(pool, balances)} icon={entry.icon} /></span>
          </button>
          {#if pool.rest.length}
            <div class="rest-icons" role="img" aria-label={`Recupero · ${pool.rest.map(rest => restNames[rest]).join(' e ')}`}>
              {#each pool.rest as rest (rest)}
                <span title={restNames[rest]}><Icon name={rest === 'short' ? 'rest-short' : 'rest-long'} size={15} /></span>
              {/each}
            </div>
          {/if}
        </li>
      {/each}
    </ul>
  </section>
  <div class="groups">
    {#each otherGroups as group (group.label)}
      <section class="group" aria-label={group.label}>
        <h3>{group.label}</h3>
        <ul>
          {#each group.entries as entry (entry.name)}
            {@const favorite = findAttackFavorite(entry.name, multiclass)}
            <li class="entry">
              <button type="button" aria-haspopup="dialog" class="entry-button" onclick={() => oninspect(entry.name)}>
                <span class="entry-icon"><Icon name={entry.icon} size={18} /></span>
                <span class="entry-content">
                  <span class="entry-name">{entry.name}</span>
                  <span class="entry-summary">{entry.summary}</span>
                  <small>{entry.source}</small>
                </span>
                {#if !favorite}<span class="chevron"><Icon name="chevron-right" size={15} /></span>{/if}
              </button>
              {#if favorite}
                <FavoriteToggle opensDetail name={entry.name} active={favoriteIds.includes(favorite.id)} ontoggle={opener => ontogglefavorite(favorite.id, opener)} />
              {/if}
            </li>
          {/each}
        </ul>
      </section>
    {/each}
  </div>
</section>

<style>
  .resources { width: min(100%, 70rem); margin-inline-end: auto; }
  .resources header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2) var(--space-3);
    flex-wrap: wrap;
    padding-block-end: var(--space-3);
    border-block-end: 1px solid var(--border-strong);
  }
  h2 { margin: 0; font: var(--weight-regular) var(--section-size) / var(--section-line-height) var(--heading); }
  h3 { margin: 0 0 var(--space-2); font: var(--weight-regular) var(--subsection-size) / var(--subsection-line-height) var(--heading); }
  .rest-shortcuts { display: flex; flex-wrap: wrap; gap: var(--space-2); }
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
  .tracked-section { margin-block-start: var(--space-4); }
  ul { list-style: none; padding: 0; margin: 0; }
  .tracked-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 13.5rem), 1fr)); gap: var(--space-3); }
  .tracked-card {
    display: grid;
    grid-template-rows: 1fr auto;
    min-width: 0;
    border: 1px solid var(--border);
    border-inline-start: 2px solid color-mix(in srgb, var(--accent) 56%, var(--border));
    border-radius: var(--radius-panel);
    background: var(--surface);
  }
  .card-button, .entry-button {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: start;
    gap: var(--space-1) var(--space-2);
    min-width: 0;
    min-height: var(--control-min);
    border: 0;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--ink);
    text-align: left;
  }
  .card-button { grid-template-rows: auto 1fr auto; padding: var(--density-padding) var(--space-3) var(--space-2); }
  .card-button:hover, .entry-button:hover { background: var(--raised); }
  .card-button:focus-visible, .entry-button:focus-visible { outline-offset: -2px; }
  .card-icon, .entry-icon { display: grid; place-items: center; color: var(--accent); }
  .card-icon { width: 2.2rem; height: 2.2rem; border-radius: 50%; background: color-mix(in srgb, var(--accent) 13%, transparent); }
  .entry-icon { width: 1.55rem; min-height: 1.55rem; }
  .card-heading, .entry-content { display: grid; min-width: 0; gap: .16rem; }
  .entry-name { font: var(--weight-regular) 1.12rem / 1.18 var(--heading); }
  .entry-summary { font-size: var(--control-size); }
  .card-button .entry-summary { grid-column: 2 / -1; }
  small, .chevron { color: var(--muted); font-size: var(--caption-size); }
  .entry-pool { grid-column: 2 / -1; display: flex; padding-block-start: var(--space-1); }
  .rest-icons { display: flex; gap: var(--space-1); align-items: center; color: var(--muted); padding: 0 var(--space-3) var(--space-2); justify-content: end; }
  .rest-icons span { display: flex; }
  .groups { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: var(--space-4) var(--space-6); margin-block-start: var(--space-5); }
  .group { min-width: 0; }
  .group > ul { display: grid; gap: var(--space-1); }
  .entry {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    padding-inline-end: var(--space-1);
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: color-mix(in srgb, var(--surface) 60%, var(--bg));
  }
  .entry-button { flex: 1; padding: var(--space-2); }
  @media (max-width: 52rem) { .tracked-grid { grid-template-columns: repeat(2, minmax(0, 1fr)); } }
  @media (max-width: 42rem) { .groups { grid-template-columns: minmax(0, 1fr); } }
  @media (max-width: 34rem) { .tracked-grid { grid-template-columns: minmax(0, 1fr); } }
  @media (pointer: coarse) { .rest-shortcut { min-height: var(--control-min); } }
</style>
