<script lang="ts">
  import AbilityFrame from './AbilityFrame.svelte';
  import plaque from './plaque.svg?raw';
  import AbilityIndicator from './AbilityIndicator.svelte';
  import StatRow from './StatRow.svelte';
  import { signed, type AbilityCode, type CompanionAbility, type CompanionCheck, type HeaderMetric } from './model';

  let { abilities, savingThrows, skills, proficiency, passivePerception, metrics, theme, oninspect }: {
    theme: 'light' | 'dark'; metrics: readonly HeaderMetric[]; abilities: readonly CompanionAbility[];
    savingThrows: readonly CompanionCheck[]; skills: readonly CompanionCheck[]; proficiency?: number;
    passivePerception?: number; oninspect: (title: string) => void;
  } = $props();
  const uid = $props.id();

  // External SVG images can see the system theme instead of the sheet theme in WebKit.
  function frameImage(svg: string, color: string, hover = false) {
    const paper = svg.replace('fill="#201d24"', `fill="${color}"`);
    const image = hover ? paper.replace('fill-opacity=".58"', 'fill-opacity=".1"') : paper;
    return `url("data:image/svg+xml,${encodeURIComponent(image)}")`;
  }

  let paper = $derived(theme === 'light' ? '#fff9ef' : '#201d24');
  let accent = $derived(theme === 'light' ? '#744b23' : '#dfb883');
  const indicators = $derived<{ title: string; label: [string, string]; value: string }[]>([
    { title: 'Bonus di competenza', label: ['Bonus', 'Competenza'], value: signed(proficiency) },
    { title: 'Percezione passiva', label: ['Percezione', 'Passiva'], value: String(passivePerception ?? '—') },
  ]);

  const abilityOrder: AbilityCode[] = ['FOR', 'COS', 'DES', 'INT', 'SAG', 'CAR'];
  const cardHeights = $state<Partial<Record<AbilityCode, number>>>({});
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
    skills: skills.filter((skill) => skill.ability === code),
  })));
</script>

<section class="stats"
  style:--plaque-image={frameImage(plaque, paper)} style:--plaque-hover={frameImage(plaque, accent, true)} aria-labelledby={uid}>
  <h2 id={uid} class="visually-hidden">Caratteristiche</h2>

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
        <article class="ability-card" data-ability={ability.code} aria-labelledby={`${uid}-${ability.code}`}>
          <AbilityFrame/>
          <h3 id={`${uid}-${ability.code}`}><AbilityIndicator {ability} {oninspect} /></h3>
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
  .derived-indicator::after {
    z-index: -1;
    content: "";
    position: absolute;
    inset: 0;
    pointer-events: none;
    border: 0 solid transparent;
  }
  .ability-card {
    container-type: inline-size;
  }
  h3 { margin: 0; }
  .ability-checks {
    margin-inline: 9%;
    padding-block-end: 10.3cqw;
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
  .derived-indicator::after { border-image: var(--plaque-image) 14 fill / 12px / 0 stretch; }
  .derived-indicator:hover::after { border-image-source: var(--plaque-hover); }
  .derived .derived-value { grid-row: 1; }
  .derived-value {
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
  @media (prefers-contrast:more) { .stats { --stat-trim:var(--border-strong); } }
  @media (forced-colors:active) { .ability-card, .derived-indicator { border:1px solid ButtonText; } }
</style>
