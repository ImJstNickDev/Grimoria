<script lang="ts">
  import Icon from '../../ui/Icon.svelte';
  import { restNames, type PageEntry, type ResourceCard, type ResourceGroup } from './pages-model';
  import type { RuntimeActivation, RuntimeResource, RuntimeRest } from '../runtime-api';
  import FavoriteToggle from './FavoriteToggle.svelte';
  import PoolCounter from './PoolCounter.svelte';

  let { tracked, groups, activations, favoriteIds, canFavorite, oninspect, onrest, ontogglefavorite }: {
    tracked: ResourceCard[];
    groups: ResourceGroup[];
    activations: ReadonlyMap<string, RuntimeActivation>;
    favoriteIds: Set<string>;
    canFavorite: boolean;
    oninspect: (entry: PageEntry, opener: HTMLButtonElement, resource?: RuntimeResource) => void;
    onrest: (rest: RuntimeRest) => void;
    ontogglefavorite: (entry: PageEntry, opener: HTMLButtonElement) => void;
  } = $props();
  const rests: RuntimeRest[] = ['short', 'long'];
  const heading = $props.id();
</script>

<section class="resources" aria-labelledby={heading + '-title'}>
  <header>
    <h2 class="chapter-title" id={heading + '-title'} tabindex="-1">Risorse</h2>
    <div class="rest-shortcuts" aria-label="Consulta i recuperi">
      {#each rests as rest (rest)}
        <button type="button" class="rest-shortcut" onclick={() => onrest(rest)}>
          <Icon name={rest === 'short' ? 'rest-short' : 'rest-long'} size={17} />
          <span>{restNames[rest]}</span>
        </button>
      {/each}
    </div>
  </header>
  {#if tracked.length}
    <section class="tracked-section" aria-labelledby={heading + '-tracked'}>
      <h3 id={heading + '-tracked'}>Usi disponibili</h3>
      <ul class="tracked-grid">
        {#each tracked as { entry, resource } (resource.id)}
          {@const recoveries = resource.recoveries ?? []}
          <li class="tracked-card">
            <button type="button" aria-haspopup="dialog" class="card-button"
              onclick={event => oninspect(entry, event.currentTarget, resource)}>
              <span class="card-icon"><Icon name={entry.icon} size={19} /></span>
              <span class="card-heading"><span class="entry-name">{entry.name}</span>{#if entry.source}<small>{entry.source}</small>{/if}</span>
              <span class="chevron"><Icon name="chevron-right" size={15} /></span>
              {#if entry.summary}<span class="entry-summary">{entry.summary}</span>{/if}
              <span class="entry-pool"><PoolCounter pool={{max: resource.maximum}} current={resource.current} icon={entry.icon} /></span>
            </button>
            {#if recoveries.length}
              <div class="rest-icons" role="img" aria-label={`Recupero · ${recoveries.map(item => restNames[item.rest]).join(' e ')}`}>
                {#each recoveries as {rest} (rest)}
                  <span title={restNames[rest]}><Icon name={rest === 'short' ? 'rest-short' : 'rest-long'} size={15} /></span>
                {/each}
              </div>
            {/if}
          </li>
        {/each}
      </ul>
    </section>
  {/if}
  {#if groups.length}
    <div class="groups">
      {#each groups as group (group.label)}
        <section class="group" aria-label={group.label}>
          <h3>{group.label}</h3>
          <ul>
            {#each group.entries as entry (entry.id)}
              {@const favorite = entry.favorite}
              {@const activation = activations.get(entry.id)}
              <li class="entry">
                <button type="button" aria-haspopup="dialog" class="entry-button" onclick={event => oninspect(entry, event.currentTarget)}>
                  <span class="entry-icon"><Icon name={entry.icon} size={18} /></span>
                  <span class="entry-content">
                    <span class="entry-name">{entry.name}</span>
                    {#if activation?.active}<span class="activation-state">Attivo</span>{/if}
                    {#if entry.summary}<span class="entry-summary">{entry.summary}</span>{/if}
                    {#if entry.source}<small>{entry.source}</small>{/if}
                  </span>
                  {#if !favorite || !canFavorite}<span class="chevron"><Icon name="chevron-right" size={15} /></span>{/if}
                </button>
                {#if favorite && canFavorite}
                  <FavoriteToggle opensDetail name={entry.name} active={favoriteIds.has(favorite.id)}
                    ontoggle={opener => ontogglefavorite(entry, opener)} />
                {/if}
              </li>
            {/each}
          </ul>
        </section>
      {/each}
    </div>
  {:else if !tracked.length}
    <p class="campaign-muted">Non ci sono capacità registrate per questo personaggio.</p>
  {/if}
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

  }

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
  .tracked-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 20rem), 1fr)); gap: var(--space-3); }
  .tracked-card {
    display: grid;
    position: relative;
    min-width: 0;
    border-block: 1px solid var(--border-strong);
    background: color-mix(in srgb, var(--surface) 66%, transparent);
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
  .activation-state { color: var(--accent); font-size: var(--caption-size); }
  .card-button .entry-summary { grid-column: 1 / -1; color: var(--muted); }
  small, .chevron { color: var(--muted); font-size: var(--caption-size); }
  .entry-pool { grid-column: 1 / -1; padding-inline-end: 2.5rem; display: flex; padding-block-start: var(--space-1); }
  .rest-icons { position: absolute; inset: auto 0 0 auto; display: flex; gap: var(--space-1); align-items: center; color: var(--muted); padding: 0 var(--space-3) var(--space-2); justify-content: end; }
  .rest-icons span { display: flex; }
  .groups { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: var(--space-4) var(--space-6); margin-block-start: var(--space-5); }
  .group { min-width: 0; }
  .group h3 { color: var(--accent); padding-block-end: var(--space-2); border-bottom: 1px solid var(--border-strong); }
  .group > ul { display: grid; gap: var(--space-1); }
  .entry {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    padding-inline-end: var(--space-1);
    border-bottom: 1px solid var(--border);
  }
  .entry-button { flex: 1; padding: var(--space-2); }
  @media (max-width: 52rem) { .tracked-grid { grid-template-columns: repeat(2, minmax(0, 1fr)); } }
  @media (max-width: 42rem) { .groups { grid-template-columns: minmax(0, 1fr); } }
  @media (max-width: 34rem) { .tracked-grid { grid-template-columns: minmax(0, 1fr); } }
  @media (pointer: coarse) { .rest-shortcut { min-height: var(--control-min); } }
</style>
