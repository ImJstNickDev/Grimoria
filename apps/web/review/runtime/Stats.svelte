<script lang="ts">
  import Icon, { type IconName } from '../../src/ui/Icon.svelte';
  import AbilityIndicator from './AbilityIndicator.svelte';
  import StatRow from './StatRow.svelte';
  import { abilities, getStatChecks, proficiencyBonus, savingThrows, signed, type Ability } from './fixture';

  let { multiclass = false, oninspect }: { multiclass?: boolean; oninspect: (title: string) => void } = $props();

  const statChecks = $derived(getStatChecks(multiclass));
  const indicators = $derived<{ title: string; value: string; icon: IconName }[]>([
    { title: 'Bonus di competenza', value: signed(proficiencyBonus), icon: 'proficiency' },
    { title: 'Percezione passiva', value: String(statChecks.passivePerception), icon: 'eye' },
  ]);

  const abilityOrder: Ability['code'][] = ['FOR', 'COS', 'DES', 'INT', 'SAG', 'CAR'];
  const groups = $derived(abilityOrder.map((code) => ({
    ability: abilities.find((ability) => ability.code === code)!,
    savingThrow: savingThrows.find((savingThrow) => savingThrow.ability === code)!,
    skills: statChecks.skills.filter((skill) => skill.ability === code),
  })));
</script>

<section class="stats" aria-labelledby="runtime-ability-heading">
  <h2 id="runtime-ability-heading">Caratteristiche</h2>

  <div class="derived">
    {#each indicators as indicator (indicator.title)}
      <button type="button" class="derived-indicator" onclick={() => oninspect(indicator.title)}
        aria-haspopup="dialog" aria-label={`${indicator.title}, ${indicator.value}`}>
        <span class="derived-emblem" aria-hidden="true"><Icon name={indicator.icon} size={22} /></span>
        <span class="derived-label">{indicator.title}</span>
        <strong>{indicator.value}</strong>
        <span class="derived-arrow" aria-hidden="true"><Icon name="chevron-right" size={16} /></span>
      </button>
    {/each}
  </div>

  <div class="ability-grid">
    {#each groups as { ability, savingThrow, skills: abilitySkills } (ability.code)}
      <article class="ability-card" data-ability={ability.code} aria-labelledby={`runtime-ability-${ability.code}`}>
        <h3 id={`runtime-ability-${ability.code}`}><AbilityIndicator {ability} {oninspect} /></h3>
        <div class="ability-checks">
          <StatRow stat={savingThrow} savingThrow {oninspect} />
          {#each abilitySkills as skill (skill.name)}
            <StatRow stat={skill} {oninspect} />
          {/each}
        </div>
      </article>
    {/each}
  </div>
</section>

<style>
  .stats {
    min-width: 0;
    container-type: inline-size;
    --stat-trim: color-mix(in srgb, var(--accent) 32%, var(--border));
    --stat-wash: color-mix(in srgb, var(--accent) 8%, var(--surface));
  }
  h2 {
    margin: 0;
    color: var(--ink);
    font: var(--weight-regular) var(--runtime-section-size, 1.625rem) / var(--section-line-height) var(--heading);
  }
  .derived,
  .ability-grid {
    display: grid;
    gap: max(var(--density-gap), var(--space-2));
  }
  .derived {
    grid-template-columns: repeat(2, minmax(0, 1fr));
    margin-block: var(--density-gap) calc(var(--density-gap) + var(--space-1));
  }
  .derived-indicator {
    position: relative;
    display: grid;
    grid-template-columns: max-content minmax(0, 1fr) max-content max-content;
    align-items: center;
    gap: clamp(var(--space-2), 1.6cqi, var(--space-5));
    min-width: 0;
    min-height: calc(var(--control-min) + var(--density-padding));
    padding: var(--density-padding) clamp(var(--space-2), 2cqi, var(--space-6));
    border: 1px solid var(--stat-trim);
    border-radius: var(--radius-panel) 2px;
    background:
      radial-gradient(ellipse at 12% 0%, var(--stat-wash), transparent 68%),
      var(--surface);
    color: var(--ink);
    text-align: left;
    cursor: pointer;
  }
  .derived-indicator::before,
  .derived-indicator::after {
    position: absolute;
    width: var(--space-3);
    height: var(--space-3);
    border-color: var(--stat-trim);
    border-style: solid;
    content: '';
    pointer-events: none;
  }
  .derived-indicator::before {
    inset: 3px 3px auto auto;
    border-width: 1px 1px 0 0;
  }
  .derived-indicator::after {
    inset: auto auto 3px 3px;
    border-width: 0 0 1px 1px;
  }
  .derived-emblem {
    position: relative;
    display: grid;
    place-items: center;
    width: 2rem;
    aspect-ratio: 1;
    color: var(--accent);
  }
  .derived-emblem::before {
    position: absolute;
    inset: 2px;
    transform: rotate(45deg);
    border: 1px solid var(--stat-trim);
    border-radius: 2px;
    content: '';
  }
  .derived-label {
    color: var(--ink);
    font: var(--weight-regular) var(--subsection-size) / var(--subsection-line-height) var(--heading);
    overflow-wrap: anywhere;
  }
  .derived-indicator strong {
    color: var(--accent);
    font-size: clamp(1.375rem, 3.5cqi, 1.875rem);
    font-weight: var(--weight-semibold);
    font-variant-numeric: var(--numeric);
    line-height: 1;
  }
  .derived-arrow {
    display: flex;
    color: var(--muted);
  }
  .derived-indicator:hover {
    border-color: var(--accent);
    background-color: var(--stat-wash);
  }
  .derived-indicator:focus-visible {
    outline: var(--focus-width) solid var(--focus);
    outline-offset: var(--focus-offset);
  }
  .ability-grid {
    grid-template-columns: minmax(0, 1fr);
  }
  .ability-card {
    container: ability-card / inline-size;
    position: relative;
    min-width: 0;
    padding: var(--density-padding);
    border: 1px solid var(--border);
    border-radius: var(--radius-panel);
    background: linear-gradient(160deg, var(--stat-wash), transparent 5.75rem), var(--surface);
  }
  .ability-card::before {
    position: absolute;
    inset: -1px var(--space-4) auto;
    height: 1px;
    background: linear-gradient(90deg, transparent, var(--stat-trim) 20% 80%, transparent);
    content: '';
    pointer-events: none;
  }
  .ability-card h3 {
    margin: 0;
  }
  .ability-checks {
    display: grid;
    gap: 1px;
    margin-block-start: var(--space-2);
  }
  @container (width < 31rem) {
    .derived-indicator {
      grid-template-columns: minmax(0, 1fr) max-content;
      gap: var(--space-2);
      padding-inline: var(--space-3);
    }
    .derived-emblem {
      width: 1.625rem;
      margin-inline-start: var(--space-1);
    }
    .derived-emblem :global(svg) {
      width: 1.125rem;
      height: 1.125rem;
    }
    .derived-label {
      grid-row: 2;
      grid-column: 1 / -1;
      font-size: var(--label-size);
    }
    .derived-arrow { display: none; }
  }
  @container (min-width: 31rem) {
    .ability-grid { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  }
  @container (min-width: 47rem) {
    .ability-grid { grid-template-columns: repeat(3, minmax(0, 1fr)); }
  }
</style>
