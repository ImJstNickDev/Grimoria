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
      <p class="metadata">
        <span>Elfa alta</span>
        <span>{multiclass ? `${classSummary(true)} · Circolo della Luna` : 'Druida del Circolo della Luna'}</span>
        <span>Livello 5</span>
      </p>
    {/if}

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


  </div>
</section>

<style>
  .hero {
    container: companion / inline-size;
    min-inline-size: 0;
  }

  .hero-content {
    display: grid;
    grid-template-columns: auto max-content minmax(0, 1fr);
    grid-template-areas:
      "identity health metadata"
      "dice dice stats";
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
  .inspiration:hover { background: var(--raised); }

  .metadata {
    grid-area: metadata;
    justify-self: end;
    text-align: end;
    max-inline-size: 46ch;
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
    grid-area: stats;
    justify-self: end;
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: clamp(4px, .7cqi, 10px);
  }
  .stat {
    position: relative;
    isolation: isolate;
    display: grid;
    place-items: center;
    align-content: start;
    width: clamp(3.55rem, 6.6cqi, 4.65rem);
    padding: 7px 4px 11px;
    min-height: var(--control-min);
    color: var(--ink);
  }
  .stat::before {
    content: "";
    position: absolute;
    inset: 0;
    pointer-events: none;
    border: 13px solid transparent;
    border-image: url('./plaque.svg') 14 / 13px / 0 stretch;
  }
  .stat-label {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 3px;
    width: calc(100% - 6px);
    padding-block: 0 4px;
    background: linear-gradient(90deg, transparent, var(--plaque-wash), transparent);
    border-block-end: 1px solid var(--plaque-line);
    color: var(--muted);
    font: .67rem/1.2 var(--heading);
    letter-spacing: .045em;
    text-transform: uppercase;
  }
  .hero {
    --plaque-line: color-mix(in srgb,var(--accent) 32%, transparent);
    --plaque-wash: color-mix(in srgb,var(--accent) 8%, transparent);
  }
  .stat-label :global(svg) { color: var(--accent); width: .84rem; height: .84rem; }
  .stat-value { display: flex; align-items: baseline; gap: .12em; padding-block-start: 4px; font-variant-numeric: tabular-nums; }
  .stat-value strong { font: var(--weight-medium) 1.6rem/1.02 var(--sans); color: var(--ink); }
  .stat-value small { font-size: .79rem; }
  .stat:hover { background: var(--plaque-wash); }
  .stat:focus-visible { outline-offset: 1px; }
  .compact .hero-content {
    grid-template-columns: minmax(0, max-content) max-content minmax(max-content, 1fr);
    grid-template-areas: "identity health stats";
    gap: var(--space-2);
    min-height: 3.5rem;
  }
  .compact h1 { font-size: var(--subsection-size); }
  .compact .profile-name { display: block; text-overflow: ellipsis; white-space: nowrap; }
  .compact .health { align-items: center; }
  .compact .health strong { font-size: var(--subsection-size); }
  .compact .maximum, .compact .temporary { font-size: var(--caption-size); }
  .compact .stat { width: clamp(3.1rem, 6cqi, 4rem); padding: 5px 3px 6px; }
  .compact .stat-label { padding-block-end: 1px; font-size: .6rem; }
  .compact .stat-value { padding-block-start: 1px; }
  .compact .stat-value strong { font-size: 1.1rem; }
  @container companion (max-width: 46rem) {
    .hero-content { grid-template-columns: minmax(0,max-content) max-content minmax(0,1fr); column-gap: var(--space-1); }
    .metadata { font-size: var(--caption-size); }
  }
  @container companion (max-width: 35rem) {
    .hero-content {
      grid-template-columns: minmax(0,max-content) minmax(0,1fr);
      grid-template-areas: "identity health" "dice metadata" "stats stats";
      gap: var(--space-1);
    }
    h1 { font-size: clamp(1.4rem, 6cqi, 2rem); }
    .health { align-self: center; }
    .health strong { font-size: 1.5rem; }
    .name-row { gap: 0; }
    .compact .hero-content { grid-template-columns: minmax(0,1fr) max-content; grid-template-areas: "identity health" "stats stats"; }
    .compact .stats { justify-self: end; }
    .compact .health { justify-self: end; }
  }
  @container companion (max-width: 21rem) {
    .hero-content { grid-template-columns: minmax(0,1fr) max-content; }
    .metadata { grid-column: 1 / -1; grid-row: 3; }
    .stats { grid-row: 4; }
    .stat { width: 3.05rem; }
    .compact .stats { grid-row: 2; }
    .inspiration { min-width: 36px; }
  }
  @media (pointer:coarse) { .inspiration { min-width:44px; } }
  @media (forced-colors:active) { .stat { border:1px solid ButtonText; } }
</style>
