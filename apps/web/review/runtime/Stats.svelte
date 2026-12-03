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
  const cardHeights = $state<Partial<Record<Ability['code'], number>>>({});
  const measured = $derived(abilityOrder.every((code) => (cardHeights[code] ?? 0) > 0));

  function folioRow(index: number, columns: number) {
    let row = 1 + (index % columns) * 8;
    for (let previous = index - columns; previous >= 0; previous -= columns) {
      row += (cardHeights[abilityOrder[previous]] ?? 0) + 16;
    }
    return row;
  }

  const groups = $derived(abilityOrder.map((code) => ({
    ability: abilities.find((ability) => ability.code === code)!,
    savingThrow: savingThrows.find((savingThrow) => savingThrow.ability === code)!,
    skills: statChecks.skills.filter((skill) => skill.ability === code),
  })));
</script>

<section class="stats" aria-labelledby="runtime-ability-heading">
  <h2 id="runtime-ability-heading" class="visually-hidden">Caratteristiche</h2>

  <div class="derived">
    {#each indicators as indicator (indicator.title)}
      <button type="button" class="derived-indicator" onclick={() => oninspect(indicator.title)}
        aria-haspopup="dialog" aria-label={`${indicator.title}, ${indicator.value}`}>
        <span class="derived-emblem" aria-hidden="true"><Icon name={indicator.icon} size={22} /></span>
        <span class="derived-label">{indicator.title}</span>
        <strong class="derived-value">{indicator.value}</strong>
        <span class="derived-arrow" aria-hidden="true"><Icon name="chevron-right" size={16} /></span>
      </button>
    {/each}
  </div>

  <div class="ability-grid" class:measured>
    {#each groups as { ability, savingThrow, skills: abilitySkills }, index (ability.code)}
      <article class="ability-card" data-ability={ability.code} aria-labelledby={`runtime-ability-${ability.code}`}
        bind:offsetHeight={cardHeights[ability.code]}
        style:--folio-height={cardHeights[ability.code]}
        style:--folio-pair-column={index % 2 + 1} style:--folio-pair-row={folioRow(index, 2)}
        style:--folio-trio-column={index % 3 + 1} style:--folio-trio-row={folioRow(index, 3)}>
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
    --stat-trim: color-mix(in srgb, var(--accent) 22%, var(--border-strong));
    --stat-wash: color-mix(in srgb, var(--accent) 10%, transparent);
    --stat-paper: color-mix(in srgb, var(--surface) 84%, transparent);
  }
  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    padding: 0;
    margin: -1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  .derived,
  .ability-grid {
    display: grid;
    gap: max(var(--density-gap), var(--space-2));
  }
  .derived {
    grid-template-columns: repeat(2, minmax(0, 1fr));
    margin-block-end: calc(var(--density-gap) + var(--space-2));
  }

  .derived-indicator,
  .ability-card {
    position: relative;
    isolation: isolate;
    min-width: 0;
    --corner-cut: var(--space-4);
    --foot-cut: var(--space-2);
    --frame-ink: var(--stat-trim);
  }
  /* A cut edge and its incised rule share a contour, with the fill kept translucent. */
  .derived-indicator::before,
  .ability-card::before,
  .derived-indicator::after,
  .ability-card::after {
    position: absolute;
    z-index: -1;
    inset: 0;
    content: '';
    pointer-events: none;
  }
  .derived-indicator::before,
  .ability-card::before {
    background: linear-gradient(135deg, var(--stat-wash), transparent 10rem), var(--stat-paper);
    clip-path: polygon(0 0, calc(100% - var(--corner-cut)) 0, 100% var(--corner-cut),
      100% 100%, var(--foot-cut) 100%, 0 calc(100% - var(--foot-cut)));
  }
  .derived-indicator::after,
  .ability-card::after {
    background: var(--frame-ink);
    clip-path: polygon(evenodd,
      0 0, calc(100% - var(--corner-cut)) 0, 100% var(--corner-cut),
      100% 100%, var(--foot-cut) 100%, 0 calc(100% - var(--foot-cut)), 0 0,
      1px 1px, 1px calc(100% - var(--foot-cut) - .5px),
      calc(var(--foot-cut) + .5px) calc(100% - 1px), calc(100% - 1px) calc(100% - 1px),
      calc(100% - 1px) calc(var(--corner-cut) + .5px), calc(100% - var(--corner-cut) - .5px) 1px, 1px 1px);
  }
  .derived-indicator {
    display: grid;
    grid-template-columns: max-content minmax(0, 1fr) max-content max-content;
    align-items: center;
    gap: clamp(var(--space-2), 1.6cqi, var(--space-5));
    min-height: var(--control-min);
    padding: var(--density-padding) clamp(var(--space-3), 1.8cqi, var(--space-6));
    border: 0;
    background: transparent;
    color: var(--ink);
    text-align: left;
    cursor: pointer;
    --corner-cut: var(--space-3);
    --foot-cut: var(--space-3);
  }
  .derived-indicator::before {
    background:
      linear-gradient(90deg, transparent, var(--stat-wash) 82%, transparent),
      var(--stat-paper);
  }
  .derived-emblem {
    position: relative;
    display: grid;
    place-items: center;
    width: 2rem;
    aspect-ratio: 1;
    color: var(--muted);
  }
  .derived-emblem::before {
    position: absolute;
    inset: 3px;
    rotate: 45deg;
    border: 1px solid var(--stat-trim);
    content: '';
  }
  .derived-label {
    color: var(--ink);
    font: var(--weight-regular) var(--subsection-size) / var(--subsection-line-height) var(--heading);
    overflow-wrap: anywhere;
  }
  .derived-value {
    position: relative;
    display: grid;
    place-items: center;
    min-width: 2.45ch;
    padding-block: var(--space-1);
    color: var(--accent);
    background:
      linear-gradient(90deg, transparent, var(--stat-trim), transparent) top / 100% 1px no-repeat,
      linear-gradient(90deg, transparent, var(--stat-trim), transparent) bottom / 100% 1px no-repeat;
    font: var(--weight-semibold) clamp(1.375rem, 3.5cqi, 2rem) / 1 var(--sans);
    font-variant-numeric: var(--numeric);
  }
  .derived-arrow {
    display: flex;
    color: var(--muted);
  }
  .derived-indicator:hover {
    --frame-ink: var(--accent);
    --stat-paper: color-mix(in srgb, var(--raised) 88%, transparent);
  }
  .derived-indicator:focus-visible {
    outline: var(--focus-width) solid var(--focus);
    outline-offset: var(--focus-offset);
  }

  .ability-grid {
    grid-template-columns: minmax(0, 1fr);
    align-items: start;
  }
  .ability-card {
    container: ability-card / inline-size;
    padding: var(--density-padding);
    --frame-ink: color-mix(in srgb, var(--stat-trim) 58%, var(--border));
  }
  .ability-card h3 {
    position: relative;
    margin: 0;
    padding-block-end: var(--space-2);
    background: linear-gradient(90deg, var(--stat-trim), var(--border) 67%, transparent)
      left bottom / calc(100% - var(--space-3)) 1px no-repeat;
  }
  .ability-card h3::after {
    position: absolute;
    inset: auto var(--space-1) -1px auto;
    width: 3px;
    height: 3px;
    rotate: 45deg;
    background: var(--stat-trim);
    content: '';
    pointer-events: none;
  }
  .ability-checks {
    display: grid;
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
  @container (width < 20rem) {
    .derived-indicator { padding-inline: var(--space-2); }
    .derived-label { font-size: var(--caption-size); }
  }
  /* Pixel tracks keep each card in flow and preserve DOM order while columns fill independently. */
  @container (min-width: 31rem) {
    .ability-grid.measured {
      grid-auto-rows: 1px;
      row-gap: 0;
    }
  }
  @container (31rem <= width < 47rem) {
    .ability-grid { grid-template-columns: repeat(2, minmax(0, 1fr)); }
    .measured .ability-card {
      grid-column: var(--folio-pair-column);
      grid-row: var(--folio-pair-row) / span var(--folio-height);
    }
  }
  @container (min-width: 47rem) {
    .ability-grid { grid-template-columns: repeat(3, minmax(0, 1fr)); }
    .measured .ability-card {
      grid-column: var(--folio-trio-column);
      grid-row: var(--folio-trio-row) / span var(--folio-height);
    }
  }
  @media (prefers-contrast: more) {
    .stats {
      --stat-trim: var(--border-strong);
      --stat-paper: var(--surface);
    }
    .ability-card { --frame-ink: var(--border-strong); }
  }
  @media (forced-colors: active) {
    .derived-indicator,
    .ability-card { border: 1px solid ButtonText; }
    .derived-indicator::before,
    .ability-card::before,
    .derived-indicator::after,
    .ability-card::after { display: none; }
    .ability-card h3 { border-block-end: 1px solid ButtonText; }
  }
</style>
