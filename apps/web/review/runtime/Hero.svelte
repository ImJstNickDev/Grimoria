<script lang="ts">
  import Icon from '../../src/ui/Icon.svelte';
  import { capabilityPools, classSummary, poolBalance, type Pool } from './capabilities';
  import type { HeaderMetric } from './header-sheet-metrics';

  let {
    compact = false,
    down = false,
    inspired = true,
    hp,
    temp,
    onhealth,
    oninspect,
    onprofile,
    oneffects,
    effectCount,
    metrics,
    multiclass = false,
    characterName = 'Iria Valcorvo',
    balances = {},
    canInspectHitDice = true,
  }: {
    compact?: boolean;
    down?: boolean;
    inspired?: boolean;
    hp?: number;
    temp?: number;
    onhealth: () => void;
    oninspect: (title: string) => void;
    onprofile: () => void;
    oneffects: () => void;
    effectCount: number;
    metrics: readonly HeaderMetric[];
    multiclass?: boolean;
    characterName?: string;
    balances?: Record<string, number>;
    canInspectHitDice?: boolean;
  } = $props();

  type HitDie = Pool & { faces: NonNullable<Pool['faces']> };
  let hitDice = $derived(capabilityPools(multiclass).filter(
    (pool): pool is HitDie => pool.kind === 'die' && pool.faces !== undefined,
  ));
  let current = $derived(hp ?? (down ? 0 : 38));
  let temporary = $derived(temp ?? (down ? 0 : 5));
  const maximum = 45;

  function open(event: MouseEvent & { currentTarget: HTMLButtonElement }, action: () => void) {
    event.currentTarget.focus({ preventScroll: true });
    action();
  }
</script>

{#snippet dieMarks(die: HitDie, available: number)}
  <span class="die-marks" aria-hidden="true">
    {#each Array.from({ length: die.max }) as _, index (index)}
      <span class:spent={index >= available}>
        <Icon name={die.faces === 'd8' ? 'hit-die-d8' : 'hit-die-d10'} size={19} filled={index < available} />
      </span>
    {/each}
  </span>
{/snippet}

<section class="hero" class:compact class:down aria-label={`Scheda di ${characterName}`}>
  <div class="hero-content">
    <div class="identity">
      <div class="name-row">
        <h1>
          <button type="button" class="profile" onclick={onprofile} aria-label={`Apri il profilo di ${characterName}`}>
            <span class="profile-name">{characterName}</span>
          </button>
        </h1>
        <button
          class="inspiration"
          class:inspired
          type="button"
          aria-label={inspired ? 'Ispirazione eroica disponibile' : 'Ispirazione eroica esaurita'}
          aria-haspopup="dialog"
          title="Ispirazione eroica"
          onclick={event => open(event, () => oninspect('Ispirazione eroica'))}
        >
          <Icon name="inspiration" size={compact ? 17 : 22} filled={inspired} />
        </button>
      </div>
      {#if !compact}
        <p class="metadata">
          <span>Elfa alta</span>
          <span>{multiclass ? `${classSummary(true)} · Circolo della Luna` : 'Druida del Circolo della Luna'}</span>
          <span>Livello 5</span>
        </p>
      {/if}
    </div>

    <button
      class="health"
      type="button"
      aria-haspopup="dialog"
      aria-label={`Gestisci punti ferita. ${current} su ${maximum}${temporary ? `, più ${temporary} temporanei` : ''}.`}
      onclick={event => open(event, onhealth)}
    >
      <strong>{current}</strong>
      <span class="maximum">/ {maximum} PF</span>
      {#if temporary}<span class="temporary" title="Punti ferita temporanei">+{temporary}</span>{/if}
    </button>

    {#if !compact}
      <div class="hit-dice" role="group" aria-label="Dadi Vita">
        {#each hitDice as die (die.name)}
          {@const available = poolBalance(die, balances)}
          {@const consumed = die.max - available}
          {@const description = `Dadi Vita ${die.faces}, ${available} ${available === 1 ? 'disponibile' : 'disponibili'}, ${consumed} ${consumed === 1 ? 'consumato' : 'consumati'}`}
          {#if canInspectHitDice}
            <button type="button" class="die-group" aria-label={description} aria-haspopup="dialog" onclick={event => open(event, () => oninspect(die.name))}>
              {@render dieMarks(die, available)}
            </button>
          {:else}
            <span class="die-group" role="img" aria-label={description}>
              {@render dieMarks(die, available)}
            </span>
          {/if}
        {/each}
      </div>
    {/if}

    <div class="stats" role="group" aria-label="Statistiche in gioco">
      {#each metrics as metric (metric.icon)}
        <button
          type="button"
          class="stat"
          aria-label={`${metric.title}, ${metric.value}${metric.unit ? ` ${metric.unit}` : ''}. Apri il dettaglio`}
          aria-haspopup="dialog"
          onclick={event => open(event, () => oninspect(metric.title))}
        >
          <span class="stat-label"><Icon name={metric.icon} size={compact ? 14 : 16} />{metric.label}</span>
          <span class="stat-value">
            <strong>{metric.value}</strong>
            {#if metric.unit && metric.icon !== 'size'}
              <small>{metric.unit}</small>
            {/if}
          </span>
        </button>
      {/each}
    </div>

    <button
      type="button"
      class="effects"
      class:active={effectCount > 0}
      data-effects-trigger
      aria-haspopup="dialog"
      aria-label={`Effetti attivi, ${effectCount}`}
      title={`Effetti attivi · ${effectCount}`}
      onclick={event => open(event, oneffects)}
    >
      <Icon name="effects" size={compact ? 20 : 24} />
      <span>{effectCount}</span>
    </button>
  </div>
</section>

<style>
  .hero {
    container: companion / inline-size;
    min-inline-size: 0;
  }

  .hero-content {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(16rem, 29%) max-content;
    grid-template-areas:
      "identity identity effects"
      "health stats stats"
      "dice stats stats";
    align-items: center;
    column-gap: var(--space-4);
    padding-block: var(--space-1);
  }

  .identity {
    grid-area: identity;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    column-gap: var(--space-2);
    min-inline-size: 0;
  }

  .name-row {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    min-inline-size: 0;
    max-inline-size: 100%;
  }

  h1 {
    min-inline-size: 0;
    margin: 0;
    color: var(--ink);
    font: clamp(2rem, 4.1cqi, 3.75rem)/1.1 var(--heading);
    letter-spacing: -.025em;
    overflow-wrap: anywhere;
  }

  button {
    padding: 0;
    border: 0;
    border-radius: var(--radius-control);
    color: inherit;
    background: transparent;
  }

  .profile {
    display: grid;
    align-items: center;
    min-inline-size: 0;
    min-block-size: var(--control-min);
    font: inherit;
    letter-spacing: inherit;
    text-align: start;
  }

  .profile-name {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow: hidden;
    overflow-wrap: anywhere;
  }

  .profile:hover {
    color: var(--accent);
    text-decoration: underline;
    text-decoration-thickness: 1px;
    text-underline-offset: .15em;
  }

  .inspiration {
    display: grid;
    flex: none;
    place-items: center;
    min-inline-size: var(--control-min);
    min-block-size: var(--control-min);
    color: var(--muted);
  }

  .inspiration:is(:hover, .inspired) { color: var(--accent); }
  .inspiration:hover, .effects:hover { background: var(--raised); }

  .metadata {
    margin: var(--space-1) 0;
    color: var(--muted);
    font: var(--label-size)/var(--label-line-height) var(--sans);
    overflow-wrap: anywhere;
  }

  .metadata > span:last-child { white-space: nowrap; }

  .metadata > span + span::before {
    margin-inline: var(--space-1);
    color: var(--accent);
    content: '·';
  }

  .health {
    grid-area: health;
    justify-self: start;
    display: flex;
    align-items: baseline;
    gap: var(--space-1);
    min-block-size: var(--control-min);
    padding-block: var(--space-1);
    font-variant-numeric: var(--numeric);
    white-space: nowrap;
  }

  .health strong {
    color: var(--heal);
    font-size: clamp(1.75rem, 3cqi, 2.25rem);
    font-weight: var(--weight-semibold);
    line-height: 1.15;
  }

  .health:hover strong { color: var(--accent); }
  .down .health strong { color: var(--danger); }

  .maximum, .temporary {
    color: var(--muted);
    font-size: var(--label-size);
    font-weight: var(--weight-medium);
  }

  .temporary {
    margin-inline-start: var(--space-1);
    color: var(--magic);
    font-weight: var(--weight-semibold);
  }

  .hit-dice {
    grid-area: dice;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-1);
    min-inline-size: 0;
  }

  .die-group {
    display: inline-flex;
    align-items: center;
    min-inline-size: var(--control-min);
    min-block-size: var(--control-min);
    padding-inline: var(--space-1);
    color: var(--accent);
  }

  .hit-dice > .die-group:first-child { margin-inline-start: calc(-1 * var(--space-1)); }
  button.die-group:hover { background: var(--raised); }

  .die-marks {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: var(--space-1);
  }

  .die-marks > span { display: flex; }
  .die-marks .spent { color: var(--muted); }

  .stats {
    --cut: .4375rem;
    --line: color-mix(in srgb, var(--accent) 38%, var(--border));

    grid-area: stats;
    display: grid;
    grid-template-columns: repeat(4, minmax(var(--control-min), 1fr));
    min-inline-size: 0;
    position: relative;
    isolation: isolate;
  }

  .stats::before,
  .stats::after {
    position: absolute;
    pointer-events: none;
    z-index: -1;
    clip-path: polygon(
      var(--cut) 0, calc(100% - var(--cut)) 0, 100% var(--cut),
      100% calc(100% - var(--cut)), calc(100% - var(--cut)) 100%,
      var(--cut) 100%, 0 calc(100% - var(--cut)), 0 var(--cut)
    );
    content: '';
  }

  .stats::before {
    inset: 0;
    background: var(--line);
  }

  .stats::after {
    --cut: .375rem;
    inset: 1px;
    background: color-mix(in srgb, var(--surface) 60%, var(--bg));
  }

  .stat {
    position: relative;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: .375rem;
    justify-items: center;
    align-content: center;
    min-inline-size: 0;
    min-block-size: var(--control-min);
    padding: var(--space-3) var(--space-1);
    text-align: center;
  }

  .stat + .stat::before,
  .stat + .stat::after {
    position: absolute;
    pointer-events: none;
    background: var(--line);
    content: '';
  }

  .stat + .stat::before {
    inset-block: var(--space-2);
    inset-inline-start: 0;
    inline-size: 1px;
  }

  .stat + .stat::after {
    inset-block-start: 50%;
    inset-inline-start: 0;
    inline-size: 4px;
    block-size: 4px;
    transform: translate(-50%, -50%) rotate(45deg);
  }

  .stat:hover {
    background: color-mix(in srgb, var(--accent) 9%, transparent);
  }

  .stat:focus-visible { outline-offset: -3px; }

  .stat-label {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    min-block-size: 1rem;
    color: var(--muted);
    font: var(--weight-medium) var(--caption-size)/1 var(--heading);
    letter-spacing: .035em;
    white-space: nowrap;
  }

  .stat-label :global(svg) { flex: none; color: var(--accent); }

  .stat-value {
    display: flex;
    align-items: baseline;
    gap: var(--space-1);
    color: var(--ink);
    font-variant-numeric: var(--numeric);
    line-height: 1;
    white-space: nowrap;
  }

  .stat-value strong {
    font-size: clamp(1.5rem, 2.5cqi, 1.875rem);
    font-weight: var(--weight-medium);
    line-height: 1;
  }

  .stat-value small {
    color: var(--muted);
    font-size: var(--caption-size);
    font-weight: var(--weight-medium);
  }

  .effects {
    grid-area: effects;
    align-self: start;
    justify-self: end;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-1);
    min-inline-size: var(--control-min);
    min-block-size: var(--control-min);
    padding-inline: var(--space-2);
    color: var(--muted);
    font: var(--weight-semibold) var(--label-size)/1 var(--sans);
    font-variant-numeric: var(--numeric);
  }

  .effects.active { color: var(--concentration); }

  .compact .hero-content {
    grid-template-columns: minmax(0, max-content) auto minmax(max-content, 1fr) max-content;
    grid-template-areas: "identity health stats effects";
    column-gap: var(--space-4);
    min-block-size: 3.5rem;
  }

  .compact .identity { display: block; }
  .compact h1 { font-size: var(--subsection-size); }

  .compact .profile-name {
    display: block;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .compact .health {
    align-self: center;
    align-items: center;
  }

  .compact .health strong { font-size: var(--subsection-size); }
  .compact .maximum, .compact .temporary { font-size: var(--caption-size); }

  .compact .stats {
    justify-self: end;
    grid-template-columns: repeat(4, minmax(3.75rem, 1fr));
  }

  .compact .stat {
    gap: .125rem;
    padding: var(--space-1);
  }

  .compact .stat-label { min-block-size: .875rem; }
  .compact .stat-value strong { font-size: var(--body-size); }
  .compact .effects { align-self: center; }

  @media (forced-colors: active) {
    .stats { border: 1px solid ButtonText; }
    .stat + .stat { border-inline-start: 1px solid ButtonText; }
  }

  @container companion (width < 44rem) {
    .compact .hero-content { column-gap: var(--space-1); }
  }

  @container companion (width < 31rem) {
    .hero-content {
      grid-template-columns: minmax(0, 1fr) max-content;
      grid-template-areas:
        "identity effects"
        "health effects"
        "dice dice"
        "stats stats";
      row-gap: var(--space-1);
    }
  }

  @container companion (width < 35rem) {
    .compact .hero-content {
      grid-template-columns: minmax(0, 1fr) max-content max-content;
      grid-template-areas:
        "identity health health"
        "stats stats effects";
    }

    .compact h1 { font-size: clamp(1.05rem, 4.6cqi, 1.35rem); }
    .compact .health { justify-self: end; }
    .compact .stats {
      justify-self: stretch;
      grid-template-columns: repeat(4, minmax(var(--control-min), 1fr));
    }
  }

  @container companion (width < 23rem) {
    h1 { font-size: clamp(1.5rem, 8cqi, 2rem); }
    .stat { padding-inline: var(--space-1); }
    .stat-value { gap: .15rem; }
    .stat-value strong { font-size: 1.375rem; }
  }

  @container companion (width < 18rem) {
    .stat { padding-inline: .125rem; }
    .stat-label {
      gap: .125rem;
      font-size: .75rem;
      letter-spacing: 0;
    }
    .stat-label :global(svg) { inline-size: .875rem; block-size: .875rem; }
    .compact .stat-label :global(svg) { inline-size: .75rem; block-size: .75rem; }
  }
</style>
