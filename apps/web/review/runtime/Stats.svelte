<script lang="ts">
  import LayoutGrid from '@lucide/svelte/icons/layout-grid';
  import Scan from '@lucide/svelte/icons/scan';
  import Icon from '../../src/ui/Icon.svelte';
  import AbilityIndicator from './AbilityIndicator.svelte';
  import Resources from './Resources.svelte';
  import StatRow from './StatRow.svelte';
  import { abilities, defenses, passivePerception, proficiencyBonus, savingThrows, signed, skills } from './fixture';

  let { grouped, ontoggle, oninspect, balances }: {
    grouped: boolean;
    ontoggle: () => void;
    oninspect: (title: string) => void;
    balances?: Record<string, number>;
  } = $props();

  const groups = abilities.map((ability, index) => ({
    ability,
    savingThrow: savingThrows[index]!,
    skills: skills.filter((skill) => skill.ability === ability.code),
  }));
</script>

<div class="stats">
  <div class="grid" class:grouped>
    <section class="scores" aria-labelledby="runtime-ability-heading">
      <h2 id="runtime-ability-heading">Caratteristiche</h2>
      <div class="score-grid">
        {#each abilities as ability (ability.code)}
          <AbilityIndicator {ability} {oninspect} />
        {/each}
      </div>
      <div class="derived">
        <button type="button" class="detail-button" onclick={() => oninspect('Bonus di competenza')}>
          <Icon name="proficiency" size={18} />
          <span>Bonus di competenza</span>
          <strong>{signed(proficiencyBonus)}</strong>
        </button>
        <button type="button" class="detail-button" onclick={() => oninspect('Percezione passiva')}>
          <Icon name="eye" size={18} />
          <span>Percezione passiva</span>
          <strong>{passivePerception}</strong>
        </button>
      </div>
    </section>

    <div class="resources">
      <Resources {oninspect} {balances} />
    </div>

    {#if !grouped}
      <section class="saves" aria-labelledby="runtime-saves-heading">
        <h2 id="runtime-saves-heading">Tiri salvezza</h2>
        <div class="rows">
          {#each groups as group (group.ability.code)}
            <StatRow stat={group.savingThrow} label={group.ability.label} {oninspect} />
          {/each}
        </div>
      </section>
    {/if}

    <section class="checks" aria-labelledby="runtime-checks-heading">
      <div class="checks-heading">
        <h2 id="runtime-checks-heading">{grouped ? 'Abilità e tiri salvezza' : 'Abilità'}</h2>
        <button type="button" class="sort-toggle" aria-pressed={grouped} onclick={ontoggle}>
          <LayoutGrid aria-hidden="true" size={16} strokeWidth={1.75} />
          Per caratteristica
        </button>
      </div>
      {#if grouped}
        {#each groups as group (group.ability.code)}
          <div class="check-group">
            <h3>{group.ability.label} <span>{group.ability.code}</span></h3>
            <StatRow stat={group.savingThrow} label="Tiro salvezza" {oninspect} />
            {#each group.skills as skill (skill.name)}
              <StatRow stat={skill} {oninspect} />
            {/each}
          </div>
        {/each}
      {:else}
        <div class="rows">
          {#each skills as skill (skill.name)}
            <StatRow stat={skill} showAbility {oninspect} />
          {/each}
        </div>
      {/if}
    </section>

    <section class="defenses" aria-labelledby="runtime-defenses-heading">
      <h2 id="runtime-defenses-heading">Difese e sensi</h2>
      {#each defenses as defense (defense.name)}
        <button type="button" class="detail-button" onclick={() => oninspect(defense.name)}>
          <Icon name={defense.icon} size={18} />
          <span>{defense.name}</span>
          <span class="defense-value">{defense.value}</span>
        </button>
      {/each}
      <button type="button" class="detail-button" onclick={() => oninspect('Taglia')}>
        <Scan aria-hidden="true" size={18} strokeWidth={1.75} />
        <span>Taglia</span>
        <span class="defense-value">Media</span>
      </button>
    </section>
  </div>
</div>

<style>
  .stats {
    --runtime-section-size: min(var(--section-size), 1.625rem);
    container-type: inline-size;
  }
  .grid {
    display: grid;
    align-items: start;
    grid-template-columns: minmax(0, 1fr);
    gap: var(--space-7);
  }
  h2, h3 {
    margin: 0;
    color: var(--ink);
    font: var(--weight-regular) var(--runtime-section-size) / var(--section-line-height) var(--heading);
  }
  .scores h2, .saves h2, .defenses h2 { padding-block-end: var(--space-2); border-bottom: 1px solid var(--border); }
  .score-grid {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: var(--space-2);
    align-items: start;
    padding: var(--space-3) 0;
  }
  .derived { border-top: 1px solid var(--border); }
  .detail-button {
    display: grid;
    grid-template-columns: min-content minmax(0, 1fr) max-content;
    align-items: center;
    gap: var(--space-2);
    width: 100%;
    min-height: max(2rem, calc(var(--density-gap) + 1.65rem));
    padding: var(--space-1);
    border: 0;
    border-bottom: 1px solid var(--border);
    background: transparent;
    color: var(--ink);
    font-size: var(--control-size);
    text-align: left;
    cursor: pointer;
  }
  .detail-button > :global(svg) { color: var(--accent); }
  .detail-button:hover { background: var(--surface); }
  .detail-button:focus-visible, .sort-toggle:focus-visible {
    outline: var(--focus-width) solid var(--focus);
    outline-offset: 0;
  }
  .detail-button strong { font-weight: var(--weight-semibold); font-variant-numeric: var(--numeric); }
  .defense-value { color: var(--muted); font-size: var(--caption-size); text-align: right; }
  .checks-heading {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    min-height: calc(var(--runtime-section-size) * var(--section-line-height) + var(--space-2));
    padding-block-end: var(--space-2);
    border-bottom: 1px solid var(--border);
  }
  .checks-heading h2 { flex: 1 1 8rem; }
  .sort-toggle {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    min-height: 2rem;
    padding: var(--space-1) var(--space-2);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--muted);
    font-size: var(--caption-size);
    font-weight: var(--weight-medium);
    line-height: var(--caption-line-height);
    white-space: nowrap;
    cursor: pointer;
  }
  .sort-toggle:hover { background: var(--raised); color: var(--ink); }
  .sort-toggle[aria-pressed='true'] {
    border-color: var(--selection);
    background: color-mix(in srgb, var(--selection) 14%, var(--bg));
    color: var(--ink);
  }
  .check-group { padding-block-start: var(--space-4); }
  .check-group h3 {
    display: flex;
    align-items: baseline;
    gap: var(--space-2);
    padding-inline: var(--space-1);
    font-size: var(--subsection-size);
  }
  .check-group h3 span {
    color: var(--muted);
    font: var(--weight-semibold) var(--caption-size) / var(--caption-line-height) var(--sans);
    letter-spacing: .05em;
  }
  @media (pointer: coarse) { .detail-button, .sort-toggle { min-height: var(--control-min); } }
  @container (max-width: 53.99rem) {
    .score-grid { width: min(100%, 24rem); margin-inline: auto; }
  }
  @container (min-width: 54rem) {
    .grid {
      grid-template-columns: minmax(0, 1fr) minmax(0, 1.12fr);
      grid-template-areas: 'scores resources' 'saves checks' 'defenses checks';
      grid-template-rows: auto auto minmax(0, 1fr);
      gap: var(--space-6) var(--space-7);
    }
    .grid.grouped { grid-template-areas: 'scores resources' 'checks defenses'; grid-template-rows: auto auto; }
    .scores { grid-area: scores; }
    .resources { grid-area: resources; }
    .saves { grid-area: saves; }
    .checks { grid-area: checks; }
    .defenses { grid-area: defenses; }
  }
  @container (min-width: 66rem) {
    .grid, .grid.grouped {
      grid-template-columns: minmax(0, 30fr) minmax(0, 38fr) minmax(0, 32fr);
      grid-template-areas: 'scores checks resources' 'saves checks defenses' '. checks .';
      grid-template-rows: auto auto minmax(0, 1fr);
    }
    .grid.grouped { grid-template-areas: 'scores checks resources' '. checks defenses' '. checks .'; }
  }
  @media (forced-colors: active) {
    .sort-toggle[aria-pressed='true'] { background: Highlight; color: HighlightText; }
  }
</style>
