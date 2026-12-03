<script lang="ts">
  import AbilityIndicator from './AbilityIndicator.svelte';
  import StatRow from './StatRow.svelte';
  import { abilities, getStatChecks, proficiencyBonus, savingThrows, signed, type Ability } from './fixture';

  import type { HeaderMetric } from './header-sheet-metrics';

  let { multiclass = false, metrics, oninspect }: { metrics: readonly HeaderMetric[]; multiclass?: boolean; oninspect: (title: string) => void } = $props();

  const statChecks = $derived(getStatChecks(multiclass));
  const indicators = $derived<{ title: string; label: [string, string]; value: string }[]>([
    { title: 'Bonus di competenza', label: ['Bonus', 'Competenza'], value: signed(proficiencyBonus) },
    { title: 'Percezione passiva', label: ['Percezione', 'Passiva'], value: String(statChecks.passivePerception) },
  ]);

  const abilityOrder: Ability['code'][] = ['FOR', 'COS', 'DES', 'INT', 'SAG', 'CAR'];
  const cardHeights = $state<Partial<Record<Ability['code'], number>>>({});
  const measured = $derived(abilityOrder.every((code) => (cardHeights[code] ?? 0) > 0));

  function folioRow(index: number, columns: number) {
    let row = 1;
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

  <div class="metric-strip">
    {#each metrics as metric (metric.icon)}
      <button type="button" class="derived-indicator metric" onclick={() => oninspect(metric.title)}
        aria-haspopup="dialog" aria-label={`${metric.title}, ${metric.value} ${metric.unit ?? ''}`}>
        <span class="derived-label">{metric.label.toUpperCase()}</span>
        <strong class="derived-value">{metric.value}{metric.unit && metric.icon !== 'size' ? ' ' + metric.unit : ''}</strong>
      </button>
    {/each}
  </div>

  <div class="ability-grid" class:measured>
    {#each groups as { ability, savingThrow, skills: abilitySkills }, index (ability.code)}
      <div class="folio-group"
        bind:offsetHeight={cardHeights[ability.code]}
        style:--folio-height={cardHeights[ability.code]}
        style:--folio-pair-column={index % 2 + 1} style:--folio-pair-row={folioRow(index, 2)}
        style:--folio-trio-column={index % 3 + 1} style:--folio-trio-row={folioRow(index, 3)}>
        {#if ability.code === 'COS'}
          <div class="derived">
            {#each indicators as indicator (indicator.title)}
              <button type="button" class="derived-indicator" onclick={() => oninspect(indicator.title)}
                aria-haspopup="dialog" aria-label={`${indicator.label.join(' ')}, ${indicator.value}`}>
                <span class="derived-label">{indicator.label[0]}<br />{indicator.label[1]}</span>
                <strong class="derived-value">{indicator.value}</strong>
              </button>
            {/each}
          </div>
        {/if}
        <article class="ability-card" data-ability={ability.code} aria-labelledby={`runtime-ability-${ability.code}`}>
          <h3 id={`runtime-ability-${ability.code}`}><AbilityIndicator {ability} {oninspect} /></h3>
          <div class="ability-checks">
            <StatRow stat={savingThrow} savingThrow {oninspect} />
            {#each abilitySkills as skill (skill.name)}
              <StatRow stat={skill} {oninspect} />
            {/each}
          </div>
        </article>
      </div>
    {/each}
  </div>
</section>

<style>
  .stats {
    min-width: 0;
    container-type: inline-size;
    --stat-trim: color-mix(in srgb, var(--accent) 22%, var(--border-strong));
    --stat-wash: color-mix(in srgb, var(--accent) 10%, transparent);
    --stat-paper: color-mix(in srgb, var(--surface) 58%, transparent);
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


  .ability-grid {
    display: grid;
    gap: var(--space-4);
    grid-template-columns: minmax(0, 1fr);
    align-items: start;
  }
  .folio-group { min-inline-size: 0; align-self: start; }
  .ability-card, .derived-indicator { position: relative; isolation: isolate; min-width: 0; }
  .ability-card::before, .derived-indicator::before {
    content: "";
    pointer-events: none;
    position: absolute;
    inset: 3px;
    z-index: -1;
    background: var(--stat-paper);
    clip-path: polygon(14px 0,calc(100% - 14px) 0,100% 14px,100% calc(100% - 12px),calc(100% - 10px) calc(100% - 6px),55% calc(100% - 6px),50% 100%,45% calc(100% - 6px),10px calc(100% - 6px),0 calc(100% - 12px),0 14px);
  }
  .ability-card::after, .derived-indicator::after {
    content: "";
    position: absolute;
    inset: 0;
    pointer-events: none;
    border: 20px solid transparent;
    border-image: url('./folio.svg') 20 / 18px / 0 stretch;
  }
  .ability-card {
    padding: var(--space-2) var(--space-3) var(--space-4);
  }
  h3 { margin: 0; }
  .ability-checks {
    border-block-start: 1px solid var(--stat-trim);
    padding-block-start: 2px;
  }
  .metric-strip {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: var(--space-4);
    margin-block-end: var(--space-4);
  }
  @container (max-width: 23rem) {
    .metric-strip { grid-template-columns: repeat(2, minmax(0, 1fr)); gap: var(--space-2); }
  }
  .derived {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-2);
    margin-block-end: var(--space-3);
  }
  .derived-indicator {
    display: grid;
    justify-items: center;
    align-content: center;
    grid-template-columns: 1fr;
    gap: var(--space-1);
    padding: var(--space-2) 5px var(--space-3);
    background: none;
    border: 0;
    color: var(--ink);
  }
  .derived-indicator::after { border-image: url('./plaque.svg') 14 / 12px / 0 stretch; }
  .derived-indicator:hover::before { background:var(--stat-wash); }
  .derived-value {
    grid-area: 1 / 1;
    justify-self: center;
    color: var(--ink);
    font: var(--weight-medium) 1.55rem/1.05 var(--sans);
    font-variant-numeric: tabular-nums;
  }
  .derived-label { grid-column:1 / -1; color: var(--muted); font: var(--label-size)/1.22 var(--heading); text-wrap: balance; }
  @container (min-width:31rem) {
    .ability-grid.measured { grid-auto-rows: 1px; row-gap: 0; }
  }
  @container (31rem <= width < 47rem) {
    .ability-grid { grid-template-columns: repeat(2,minmax(0,1fr)); }
    .measured .folio-group { grid-column:var(--folio-pair-column); grid-row:var(--folio-pair-row) / span var(--folio-height); }
  }
  @container (min-width:47rem) {
    .ability-grid { grid-template-columns: repeat(3,minmax(0,1fr)); }
    .measured .folio-group { grid-column:var(--folio-trio-column); grid-row:var(--folio-trio-row) / span var(--folio-height); }
  }
  @media (prefers-contrast:more) { .stats { --stat-paper:var(--surface); --stat-trim:var(--border-strong); } }
  @media (forced-colors:active) { .ability-card, .derived-indicator { border:1px solid ButtonText; } }
</style>
