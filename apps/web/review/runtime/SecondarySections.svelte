<script lang="ts">
  import Icon, { type IconName } from '../../src/ui/Icon.svelte';
  import { getAttackFavoriteGroups, type AttackFavorite } from './favorites';

  let { favoriteIds, multiclass = false, oninspect }: {
    favoriteIds: readonly string[];
    multiclass?: boolean;
    oninspect: (name: string, trigger: HTMLButtonElement) => void;
  } = $props();

  const attackGroups = $derived(getAttackFavoriteGroups(favoriteIds, multiclass));

  type Competence = { name: string; source: string };
  type CompetenceGroup = { label: string; icon: IconName; entries: Competence[] };

  const groups = $derived<CompetenceGroup[]>([
    {
      label: 'Armature', icon: 'armor',
      entries: [
        { name: 'Armature leggere', source: 'Druido' },
        ...(multiclass ? [{ name: 'Armature medie', source: 'Multiclasse · Guerriero 1' }] : []),
        { name: 'Scudi', source: 'Druido' },
      ],
    },
    {
      label: 'Armi', icon: 'mastery',
      entries: [
        { name: 'Armi semplici', source: 'Druido' },
        ...(multiclass ? [{ name: 'Armi da guerra', source: 'Multiclasse · Guerriero 1' }] : []),
      ],
    },
    {
      label: 'Strumenti', icon: 'equipment',
      entries: [
        { name: 'Borsa da erborista', source: 'Druido' },
        { name: 'Strumenti da cartografo', source: 'Background Guida' },
      ],
    },
    {
      label: 'Lingue', icon: 'book-open',
      entries: [
        { name: 'Comune', source: 'Lingua iniziale' },
        { name: 'Elfico', source: 'Lingua scelta' },
        { name: 'Halfling', source: 'Lingua scelta' },
        { name: 'Druidico', source: 'Druido' },
      ],
    },
  ]);
</script>

{#snippet attackSummary(favorite: AttackFavorite)}
  <span class="attack-name">{favorite.name}</span>
  <span class="attack-values">
    <span class="attack-check">
      {#if favorite.check.kind === 'attack'}
        <strong>{favorite.checkLabel}</strong> a colpire
      {:else}
        <strong>CD {favorite.check.dc}</strong> {favorite.check.ability}
      {/if}
    </span>
    <span class="attack-damage">
      <Icon name={favorite.damageIcon} size={16} />
      <span><strong>{favorite.damage}</strong> {favorite.damageType}</span>
    </span>
  </span>
{/snippet}

<div class="secondary-sections">
  <section class="attack-favorites" aria-labelledby="favorite-attacks-heading">
    <h2 id="favorite-attacks-heading" tabindex="-1">Elementi offensivi</h2>
    {#if attackGroups.length}
      <div class="attack-groups">
        {#each attackGroups as group (group.kind)}
          <div class="attack-group">
            <h3 id={`favorite-attacks-${group.kind}`}>{group.label}</h3>
            <ul class="attack-list" role="list" aria-labelledby={`favorite-attacks-${group.kind}`}>
              {#each group.favorites as favorite (favorite.id)}
                <li>
                  <button type="button" class="attack-summary" aria-haspopup="dialog"
                    data-favorite-summary={favorite.id} onclick={(event) => oninspect(favorite.name, event.currentTarget)}>
                    {@render attackSummary(favorite)}
                    <span class="attack-disclosure" aria-hidden="true"><Icon name="chevron-right" size={16} /></span>
                  </button>
                </li>
              {/each}
            </ul>
          </div>
        {/each}
      </div>
    {:else}
      <div class="empty-attacks">
        <Icon name="mastery" size={23} />
        <p>Aggiungi armi da Inventario, trucchetti offensivi da Magia o tratti offensivi da Risorse.</p>
      </div>
    {/if}
  </section>

  <section aria-labelledby="competences-heading">
    <h2 id="competences-heading">Competenze</h2>
    <div class="competence-grid">
      {#each groups as group (group.label)}
        <details class="competence-group">
          <summary>
            <Icon name={group.icon} size={24} />
            <span class="competence-title">{group.label}</span>
            <span class="disclosure" aria-hidden="true"><Icon name="chevron-right" size={16} /></span>
            <span class="competence-summary">{group.entries.map((entry) => entry.name).join(' · ')}</span>
          </summary>
          <ul class="competence-detail">
            {#each group.entries as entry (entry.name)}
              <li>
                <span class="competence-name">{entry.name}</span>
                <span class="competence-source">{entry.source}</span>
              </li>
            {/each}
          </ul>
        </details>
      {/each}
    </div>
  </section>
</div>

<style>
  .secondary-sections {
    display: grid;
    gap: clamp(var(--space-6), 4vw, var(--space-10));
    min-width: 0;
  }
  section {
    min-width: 0;
  }
  h2 {
    margin: 0 0 max(var(--density-gap), var(--space-2));
    color: var(--ink);
    font: var(--weight-regular) var(--runtime-section-size, 1.625rem) / var(--section-line-height) var(--heading);
  }
  #favorite-attacks-heading,
  button.attack-summary,
  summary {
    scroll-margin-block: 9rem 6rem;
  }
  .attack-groups {
    --attack-gap: clamp(var(--space-3), 2vw, var(--space-6));
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, max(14.5rem, (100% - 2 * var(--attack-gap)) / 3)), 1fr));
    align-items: start;
    gap: var(--attack-gap);
  }
  .attack-group {
    min-width: 0;
  }
  .attack-group h3 {
    margin: 0 0 var(--space-2);
    color: var(--muted);
    font: var(--weight-semibold) var(--label-size) / var(--control-line-height) var(--sans);
  }
  .attack-list {
    container: attack-list / inline-size;
    margin: 0;
    padding: 0;
    list-style: none;
    border-block: 1px solid var(--border);
    background: color-mix(in srgb, var(--surface) 48%, transparent);
  }
  .attack-list li + li {
    border-block-start: 1px solid var(--border);
  }
  .attack-summary {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    gap: var(--space-1) var(--space-2);
    width: 100%;
    min-height: var(--control-min);
    padding: max(var(--density-padding), var(--space-2)) var(--space-3);
    border: 0;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--ink);
    text-align: start;
  }
  button.attack-summary:hover,
  summary:hover {
    background-color: var(--surface);
  }
  .attack-name,
  .competence-title {
    font: var(--weight-regular) var(--subsection-size) / var(--subsection-line-height) var(--heading);
    overflow-wrap: anywhere;
  }
  .attack-name {
    grid-column: 1;
  }
  .attack-disclosure {
    grid-column: 2;
    grid-row: 1;
    display: flex;
    color: var(--muted);
  }
  .attack-summary:is(:hover, :focus-visible) .attack-disclosure {
    color: var(--accent);
  }
  .competence-source {
    color: var(--muted);
    font-size: var(--label-size);
    line-height: 1.3;
  }
  .attack-values {
    grid-column: 1 / -1;
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: var(--space-1) var(--space-3);
    line-height: 1.4;
    font-size: var(--control-size);
    font-variant-numeric: var(--numeric);
  }
  .attack-check {
    flex: 0 0 min(8.5rem, 100%);
    overflow-wrap: anywhere;
    color: var(--muted);
  }
  .attack-check strong {
    color: var(--accent);
  }
  .attack-damage {
    position: relative;
    max-inline-size: 100%;
    padding-inline-start: 1.35em;
    overflow-wrap: anywhere;
  }
  .attack-damage :global(svg) {
    position: absolute;
    inset-inline-start: 0;
    inset-block-start: .2em;
    width: 1em;
    height: 1em;
    color: var(--accent);
  }
  @container attack-list (max-width: 19rem) {
    .attack-values { flex-direction: column; align-items: flex-start; }
    .attack-check { flex-basis: auto; }
  }
  .attack-check strong, .attack-damage strong { font-size: inherit; line-height: inherit; }
  .empty-attacks :global(svg),
  summary > :global(svg) {
    flex: none;
    color: var(--accent);
  }
  .empty-attacks {
    display: flex;
    gap: var(--space-3);
    align-items: start;
    padding: var(--space-4);
    border-block: 1px solid var(--border);
    color: var(--muted);
  }
  .empty-attacks p {
    margin: 0;
  }
  .competence-grid {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: max(var(--density-gap), var(--space-2));
    align-items: start;
  }
  .competence-group {
    border-block: 1px solid var(--border);
    min-width: 0;
  }
  summary {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    gap: var(--space-2);
    align-items: center;
    min-height: calc(var(--control-min) + var(--space-2));
    padding: var(--space-3) var(--space-2);
    border-radius: var(--radius-control);
    list-style: none;
    cursor: pointer;
  }
  summary::-webkit-details-marker {
    display: none;
  }
  .disclosure {
    display: flex;
    color: var(--muted);
  }
  details[open] .disclosure {
    transform: rotate(90deg);
  }
  .competence-detail {
    margin: 0;
    padding: 0 var(--space-2) var(--space-3) calc(24px + var(--space-4));
    display: grid;
    gap: var(--space-2);
    list-style: none;
  }
  .competence-summary {
    grid-column: 2 / -1;
    min-height: calc(2 * var(--control-size) * var(--control-line-height));
    align-self: start;
    color: var(--muted);
    font: var(--control-size) / var(--control-line-height) var(--sans);
  }
  details[open] .competence-summary {
    display: none;
  }
  .competence-group li {
    display: grid;
    gap: 1px;
  }
  .competence-name {
    color: var(--ink);
    font-size: var(--control-size);
    font-weight: var(--weight-semibold);
  }
  :is(button.attack-summary, summary, h2[tabindex]):focus-visible {
    outline: var(--focus-width) solid var(--focus);
    outline-offset: var(--focus-offset);
  }
  @media (max-width: 62rem) {
    .competence-grid {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
  }
  @media (max-width: 27rem) {
    .competence-grid {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
