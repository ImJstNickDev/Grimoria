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
        <button
          class="health"
          type="button"
          aria-haspopup="dialog"
          aria-label={`Gestisci punti ferita. ${current} su ${maximum}${temporary ? `, più ${temporary} temporanei` : ''}.`}
          onclick={event => open(event, onhealth)}
        >
          <strong>{current}</strong>
          <span class="maximum">/{maximum} PF</span>
          {#if temporary}<span class="temporary" title="Punti ferita temporanei">+{temporary}</span>{/if}
        </button>
      </div>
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
    </div>

    {#if !compact}
      <p class="metadata">
        <span>Elfa alta</span>
        <span>{multiclass ? `${classSummary(true)} · Circolo della Luna` : 'Druida del Circolo della Luna'}</span>
        <span>Livello 5</span>
      </p>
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
          <span class="stat-label">{metric.label}</span>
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
    grid-template-columns: minmax(0, 1fr) max-content;
    grid-template-areas:
      "identity metadata"
      "identity stats";
    align-items: center;
    column-gap: var(--space-4);
    padding-block: var(--space-1);
  }

  .identity {
    grid-area: identity;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    align-self: start;
    gap: var(--space-2);
    min-inline-size: 0;
  }

  .name-row {
    --name-size: clamp(2rem, 4.1cqi, 3.75rem);
    --star-size: 22px;
    display: flex;
    align-items: baseline;
    gap: var(--space-1);
    min-inline-size: 0;
    max-inline-size: 100%;
  }

  h1 {
    min-inline-size: 0;
    margin: 0;
    color: var(--ink);
    font: var(--name-size)/1.1 var(--heading);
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
    display: block;
    min-inline-size: 0;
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

  .name-row button { position: relative; }
  .name-row button::after {
    content: "";
    position: absolute;
    inset-inline: 0;
    inset-block-start: 50%;
    transform: translateY(-50%);
    min-height: var(--control-min);
  }

  .profile:hover {
    color: var(--accent);
    text-decoration: underline;
    text-decoration-thickness: 1px;
    text-underline-offset: .15em;
  }

  .inspiration {
    flex: none;
    text-align: center;
    font: var(--name-size)/1 var(--heading);
    min-inline-size: var(--control-min);
    color: var(--muted);
  }

  .inspiration :global(svg) { display: inline-block; vertical-align: calc((1cap - var(--star-size)) / 2); }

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
    flex: none;
    justify-self: start;
    display: flex;
    align-items: baseline;
    gap: 0;
    font-family: var(--sans);
    padding: 0;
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
    align-self: start;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-1);
    min-inline-size: 0;
  }

  .die-group {
    display: inline-flex;
    align-items: flex-start;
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
    justify-content: flex-start;
    gap: var(--space-1);
  }

  .die-marks > span { display: flex; }
  .die-marks .spent { color: var(--muted); }

  .stats {
    grid-area: stats;
    justify-self: end;
    display: grid;
    grid-template-columns: 6.5rem 6.5rem 7.5rem 8.5rem;
    gap: .75rem;
  }
  .stat {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: space-evenly;
    gap: .375rem;
    min-height: 2.75rem;
    padding: .25rem .75rem;
    background: transparent;
    color: var(--ink);
  }
  .stat::before {
    content: "";
    position: absolute;
    inset: 0;
    pointer-events: none;
    border: 9px solid transparent;
    border-image: url('./cartouche.svg') 10 / 9px / 0 stretch;
  }
  .stat-label {
    color: var(--muted);
    font: .85rem/1.15 var(--heading);
    letter-spacing: .035em;
    text-transform: uppercase;
  }
  .stat-value {
    display: inline-flex;
    align-items: baseline;
    gap: .12em;
    font: var(--weight-medium) 1.4rem/1.1 var(--sans);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .stat-value strong { font-weight: inherit; }
  .stat-value small { font-size: .82rem; }
  .stat:hover { background: color-mix(in srgb, var(--accent) 8%, transparent); }
  .stat:focus-visible { outline-offset: 1px; }
  .compact .hero-content { grid-template-areas: "identity stats"; min-height: 3.5rem; }
  .compact .identity { align-self: center; }
  .compact .name-row { --name-size: var(--subsection-size); --star-size: 17px; }
  .compact .health strong { font-size: var(--subsection-size); }
  .compact .profile-name { display: block; text-overflow: ellipsis; white-space: nowrap; }
  .compact .maximum, .compact .temporary { font-size: var(--caption-size); }
  @container companion (max-width: 48rem) {
    .hero-content { grid-template-columns: minmax(0, 3fr) minmax(0, 2fr); }
    .stats { grid-template-columns: 7rem 8.25rem; gap: .5rem .625rem; }
    .metadata { max-width: 26ch; font-size: var(--caption-size); }
  }
  @container companion (max-width: 35rem) {
    .hero-content, .compact .hero-content {
      grid-template-columns: minmax(0, 1fr);
      grid-template-areas: "identity" "metadata" "stats";
      row-gap: var(--space-1);
    }
    .compact .hero-content { grid-template-areas: "identity" "stats"; }
    .name-row { --name-size: clamp(1.25rem, 6cqi, 2rem); }
    .metadata { max-width: 100%; }
    .health strong { font-size: 1.5rem; }
    .name-row { width: 100%; gap: 0; }
    .compact .name-row { --name-size: clamp(1.1rem, 5cqi, 1.3rem); }
    .compact .profile-name { display: -webkit-box; white-space: normal; }
    .maximum, .temporary { font-size: var(--caption-size); }
    .temporary { margin-inline-start: 2px; }
    .stats { width: min(100%, 16rem); grid-template-columns: minmax(0, 1fr) minmax(0, 1.15fr); }
    .stat { padding-inline: .5rem; }
  }
  @media (forced-colors:active) { .stat { border:1px solid ButtonText; } }
</style>
