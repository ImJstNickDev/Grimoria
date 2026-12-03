<script lang="ts">
  import ArrowDown from '@lucide/svelte/icons/arrow-down';
  import Icon, { type IconName } from '../../src/ui/Icon.svelte';
  import AbilityIndicator from './AbilityIndicator.svelte';
  import StatRow from './StatRow.svelte';
  import { abilities, passivePerception, proficiencyBonus, savingThrows, signed, skills } from './fixture';

  let { oninspect }: { oninspect: (title: string) => void } = $props();

  const indicators: { title: string; value: string; icon: IconName }[] = [
    { title: 'Bonus di competenza', value: signed(proficiencyBonus), icon: 'proficiency' },
    { title: 'Percezione passiva', value: String(passivePerception), icon: 'eye' },
  ];

  const groups = abilities.map((ability, index) => ({
    ability,
    savingThrow: savingThrows[index]!,
    skills: skills.filter((skill) => skill.ability === ability.code),
  }));
  const columns = [groups.slice(0, 3), groups.slice(3)];
</script>

<section class="stats" aria-labelledby="runtime-ability-heading">
  <header class="stats-heading">
    <h2 id="runtime-ability-heading">Caratteristiche</h2>
    <a class="resource-jump" href="#runtime-resources-heading">
      Vai alle risorse
      <ArrowDown aria-hidden="true" size={14} strokeWidth={1.75} />
    </a>
  </header>

  <div class="derived">
    {#each indicators as indicator (indicator.title)}
      <button type="button" class="derived-indicator" onclick={() => oninspect(indicator.title)}
        aria-label={`${indicator.title}, ${indicator.value}`}>
        <Icon name={indicator.icon} size={22} />
        <strong>{indicator.value}</strong>
        <span>{indicator.title}</span>
      </button>
    {/each}
  </div>

  <div class="ability-columns">
    {#each columns as column}
      <div class="ability-column">
        {#each column as { ability, savingThrow, skills: abilitySkills } (ability.code)}
          <div class="ability-group" data-ability={ability.code}>
            <h3><AbilityIndicator {ability} {oninspect} /></h3>
            <StatRow stat={savingThrow} savingThrow {oninspect} />
            {#each abilitySkills as skill (skill.name)}
              <StatRow stat={skill} {oninspect} />
            {/each}
          </div>
        {/each}
      </div>
    {/each}
  </div>
</section>

<style>
  .stats {
    min-width: 0;
    container-type: inline-size;
  }
  .stats-heading {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    column-gap: var(--space-2);
  }
  h2 {
    margin: 0;
    color: var(--ink);
    font: var(--weight-regular) var(--runtime-section-size, 1.625rem) / var(--section-line-height) var(--heading);
  }
  .resource-jump {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    min-height: var(--control-min);
    border-radius: var(--radius-control);
    color: var(--accent);
    font: var(--weight-medium) var(--caption-size) / var(--caption-line-height) var(--sans);
    text-decoration: none;
  }
  .resource-jump:hover { text-decoration: underline; }
  .resource-jump:focus-visible {
    outline: var(--focus-width) solid var(--focus);
    outline-offset: var(--focus-offset);
  }
  .derived {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    margin-block: var(--space-3) var(--space-4);
    border-block: 1px solid var(--border);
  }
  .derived-indicator {
    display: grid;
    grid-template-columns: max-content max-content minmax(0, 1fr);
    gap: clamp(var(--space-1), 2cqi, var(--space-3));
    align-items: center;
    min-width: 0;
    min-height: var(--control-min);
    padding: var(--space-2) clamp(var(--space-1), 2cqi, var(--space-3));
    border: 0;
    background: transparent;
    color: var(--ink);
    text-align: left;
    cursor: pointer;
  }
  .derived-indicator + .derived-indicator { border-inline-start: 1px solid var(--border); }
  .derived-indicator > :global(svg) { color: var(--accent); }
  .derived-indicator strong {
    font-size: 1.375rem;
    font-weight: var(--weight-semibold);
    font-variant-numeric: var(--numeric);
    line-height: 1;
  }
  .derived-indicator span {
    color: var(--muted);
    font-size: var(--caption-size);
    font-weight: var(--weight-medium);
    line-height: var(--caption-line-height);
    overflow-wrap: anywhere;
  }
  .derived-indicator:hover { background: var(--surface); }
  .derived-indicator:focus-visible {
    outline: var(--focus-width) solid var(--focus);
    outline-offset: calc(-1 * var(--focus-width));
  }
  .ability-columns, .ability-column {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: var(--space-3);
    align-content: start;
  }
  .ability-group { min-width: 0; }
  .ability-group + .ability-group { border-block-start: 1px solid var(--border); }
  .ability-group :global(.saving-throw + .stat-row) { border-block-start: 1px solid var(--border); }
  h3 { margin: 0; }
  @media (width < 62rem) {
    .derived { margin-block: 0 var(--space-2); }
    .ability-columns, .ability-column { row-gap: var(--space-2); }
  }
  @media (min-width: 62rem) {
    .resource-jump { display: none; }
  }
  @container (max-width: 24rem) {
    .derived-indicator {
      grid-template-columns: max-content minmax(0, 1fr);
      row-gap: var(--space-1);
    }
    .derived-indicator span { grid-column: 1 / -1; }
  }
  @container (min-width: 29rem) {
    .ability-columns {
      grid-template-columns: repeat(2, minmax(0, 1fr));
      column-gap: var(--space-6);
    }
  }
  @container (width < 29rem) {
    .ability-column + .ability-column .ability-group:first-child { border-block-start: 1px solid var(--border); }
  }
</style>
