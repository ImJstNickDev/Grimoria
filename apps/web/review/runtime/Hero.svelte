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
          <button type="button" class="profile" title={characterName} onclick={onprofile} aria-label={`Apri il profilo di ${characterName}`}>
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
          <span class="star-anchor"><Icon name="inspiration" size={compact ? 17 : 22} filled={inspired} /></span>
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
    {#if !compact}
      <p class="metadata">
        <span>Elfa alta</span>
        <span>{multiclass ? `${classSummary(true)} · Circolo della Luna` : 'Druida del Circolo della Luna'}</span>
        <span>Livello 5</span>
      </p>
    {/if}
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



    <div class="stats" role="group" aria-label="Statistiche in gioco">
      {#each metrics as metric (metric.icon)}
        <button
          type="button"
          class="stat"
          aria-label={`${metric.title}, ${metric.value}${metric.unit ? ` ${metric.unit}` : ''}. Apri il dettaglio`}
          aria-haspopup="dialog"
          onclick={event => open(event, () => oninspect(metric.title))}
        >
          <svg class="frame" aria-hidden="true" width="100%" height="54">
            {#each [false, true] as right}
              <svg x={right ? '50%' : '0'} width="50%" height="54" viewBox="0 0 24 54" preserveAspectRatio={right ? 'xMaxYMid meet' : 'xMinYMid meet'}>
                <g transform={right ? 'translate(24 0) scale(-1 1)' : undefined}>
                  <path class="enamel" d="M512 9H24C16 9 14 5 10 5C11 12 6 16 3 19Q7 24 3 28Q7 33 4 38C9 39 13 42 13 46Q18 43 26 45H512"/>
                  <path class="scrollwork" d="M512 9H29C18 9 18 2 11 3C4 4 4 12 9 13C14 14 15 7 11 7Q9 7 9 9
                    M28 12C16 14 15 7 8 17C5 22 2 21 1 19Q1 25 6 25
                    M4 27C11 29 1 35 6 40C9 44 14 40 12 37Q10 35 9 38
                    M5 43C13 42 12 51 24 47C32 44 34 45 42 45H512"/>
                  <path class="gilt-leaf" d="M17 7Q19 1 26 3Q23 8 17 7ZM14 43Q16 38 22 39Q20 44 14 43Z"/>
                </g>
              </svg>
            {/each}
          </svg>
          <svg class="crest" width="36" height="19" viewBox="0 0 36 19" aria-hidden="true">
            <path class="crest-wing" d="M1 12Q8 14 12 8L18 2L24 8Q28 14 35 12M6 15Q12 16 15 12M30 15Q24 16 21 12"/>
            <path class="seal" d="M18 1Q21 5 26 8Q23 15 18 18Q13 15 10 8Q15 5 18 1Z"/>
            {#if metric.icon === 'armor'}
              <path class="sigil" d="M15 7L18 6L21 7V10Q21 12 18 14Q15 12 15 10Z"/>
            {:else if metric.icon === 'initiative'}
              <path class="sigil" d="M20 5L15 10H18L16.5 14L21 8.5H18Z"/>
            {:else if metric.icon === 'speed'}
              <path class="sigil" d="M14 12Q15 7 22 5Q21 12 15 12M15 12L19 8"/>
            {:else}
              <path class="sigil" d="M14 12L18 5L22 12ZM17 13.5H20"/>
            {/if}
          </svg>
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
    align-items: start;
    column-gap: var(--space-4);
    padding-block: var(--space-1);
  }

  .identity {
    grid-area: identity;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    align-self: baseline;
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
    max-width: 100%;
    letter-spacing: inherit;
    text-align: start;
  }

  .profile-name {
    display: block;
    white-space: nowrap;
    text-overflow: ellipsis;
    overflow: hidden;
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
    position: relative;
    height: auto;
    /* An explicit baseline strut also anchors the out-of-flow SVG in WebKit. */
    display: inline-block;
    font: var(--name-size)/1 var(--heading);
    min-inline-size: var(--control-min);
    color: var(--muted);
  }

  .star-anchor { position: relative; display: inline-block; width: 0; height: 0; vertical-align: baseline; }
  .inspiration::before { content: "\200b"; line-height: 1; }
  .inspiration :global(svg) { position: absolute; top: -.47cap; left: 50%; transform: translate(-50%, -50%); }

  .inspiration:is(:hover, .inspired) { color: var(--accent); }
  .inspiration:hover { background: var(--raised); }

  .metadata {
    margin-inline-start: auto;
    justify-self: end;
    text-align: end;
    max-inline-size: 46ch;
    align-self: baseline;
    margin: 0 0 0 auto;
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
    gap: 2px;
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
    display: grid;
    grid-template-columns: 1fr 1px 1fr;
    align-items: baseline;
    align-content: center;
    min-height: max(44px, var(--control-min));
    padding-inline: .75rem;
    color: var(--ink);
  }
  .frame { position: absolute; inset-inline: 0; top: 50%; transform: translateY(-50%); pointer-events: none; }
  .stat {
    --plaque-line: color-mix(in srgb, var(--accent) 36%, var(--border));
    --plaque-paper: color-mix(in srgb, var(--raised) 70%, transparent);
    background: transparent;
  }
  .stat { min-height: max(54px, var(--control-min)); }
  .enamel { fill: color-mix(in srgb, var(--accent) 5%, var(--plaque-paper)); stroke: var(--plaque-line); }
  .scrollwork, .crest-wing { stroke: var(--accent); stroke-width: .85; fill: none; stroke-linecap: round; }
  .gilt-leaf { fill: var(--accent); opacity: .8; }
  .crest { position: absolute; top: calc(50% - 27px); left: 50%; transform: translateX(-50%); pointer-events: none; }
  .seal { fill: var(--raised); stroke: var(--accent); stroke-width: .85; }
  .sigil { stroke: var(--accent); stroke-width: 1.15; stroke-linejoin: round; fill: none; }
  .compact .stat { min-height: max(44px, var(--control-min)); }
  .compact .frame { height: 54px; transform: translateY(-50%) scaleY(.81); }
  .compact .crest { top: calc(50% - 22px); height: 16px; }
  .stat-label {
    position: relative;
    justify-self: start;
    color: var(--accent);
    font: .78rem/1 var(--heading);
    letter-spacing: .065em;
    text-transform: uppercase;
  }
  .stat-value {
    position: relative;
    grid-column: 3;
    justify-self: end;
    display: inline-flex;
    align-items: baseline;
    gap: .16em;
    font: var(--weight-semibold) 1.36rem/1 var(--sans);
    letter-spacing: -.025em;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .stat-value strong { font-weight: inherit; }
  .stat-value small { color: var(--muted); font: var(--weight-medium) .78rem/1 var(--sans); }
  .stat:is(:hover, :focus-visible) {
    --plaque-line: var(--accent);
    --plaque-paper: var(--raised);
    background: transparent;
  }
  .stat:focus-visible { outline-offset: 1px; }
  .compact .hero-content { grid-template-areas: "identity stats"; min-height: 3.5rem; }
  .compact .identity { align-self: center; }
  .compact .name-row { --name-size: var(--subsection-size); --star-size: 17px; }
  .compact .health strong { font-size: var(--subsection-size); }
  .compact .profile-name { display: block; text-overflow: ellipsis; white-space: nowrap; }
  .compact .maximum, .compact .temporary { font-size: var(--caption-size); }
  @container companion (min-width: 58.01rem) {
    .hero:not(.compact) .identity { display: contents; }
    .hero:not(.compact) .hero-content { grid-template-areas: "identity metadata" "dice stats"; row-gap: var(--space-2); }
    .hero:not(.compact) .name-row { grid-area: identity; align-self: baseline; }
    .hit-dice { grid-area: dice; }
  }
  @container companion (max-width: 48rem) {
    .hero-content { grid-template-columns: minmax(0, 1fr) auto; grid-template-areas: "identity stats" "metadata stats"; }
    .metadata { justify-self: start; text-align: start; }
    .compact .hero-content { grid-template-areas: "identity stats"; }
    .stats { grid-template-columns: 7.75rem 8.25rem; gap: .5rem .625rem; }
    .metadata { max-width: 100%; font-size: var(--caption-size); }
  }
  @container companion (max-width: 38rem) {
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
    .compact .stats { row-gap: 0; }
    .maximum, .temporary { font-size: var(--caption-size); }
    .temporary { margin-inline-start: 2px; }
    .stats { width: min(calc(100% + var(--art-rail)), 17rem); grid-template-columns: minmax(0, 1fr) minmax(0, 1.08fr); }
    .stat { padding-inline: .75rem; }
  }
  @container companion (min-width: 22rem) and (max-width: 58rem) {
    .hero .hero-content { grid-template-columns: minmax(0,1fr); grid-template-areas: "identity" "metadata" "stats"; }
    .compact .hero-content { grid-template-areas: "identity" "stats"; }
    .hero .identity { display: flex; }
    .metadata { justify-self: end; text-align: end; }
    .stats { width: max-content; grid-template-columns: 6.5rem 6.5rem 7.75rem 8.5rem; }
  }
  @container companion (min-width: 22rem) and (max-width: 36rem) {
    .stats { grid-template-columns: 7.75rem 8.5rem; }
  }
  .hero:not(.compact) .name-row { width: 100%; }
  .hero:not(.compact) .metadata { text-align: end; min-width: 0; }
  @container companion (min-width: 28rem) {
    .hero:not(.compact) .identity { display: contents; }
    .hero:not(.compact) .hero-content { grid-template-columns: auto minmax(0, 1fr); grid-template-areas: "identity identity" "dice stats"; row-gap: var(--space-2); }
    .hero:not(.compact) .name-row { grid-area: identity; }
    .hit-dice { grid-area: dice; }
    .metadata { max-width: 45%; }
  }
  @container companion (max-width: 28rem) {
    .hero:not(.compact) .name-row { flex-wrap: wrap; }
    .metadata { flex-basis: 100%; }
    h1 { max-width: calc(100% - 9rem); }
    .compact h1 { max-width: none; }
  }
  @media (forced-colors:active) { .stat { border:1px solid ButtonText; } }
</style>
