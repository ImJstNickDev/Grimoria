<script lang="ts">
  import Icon, { type IconName } from '../../src/ui/Icon.svelte';
  import EffectHud from './EffectHud.svelte';
  import portraitUrl from './portrait.webp';

  let { compact = false, down = false, inspired = true, hp, temp, onhealth, oninspect }: {
    compact?: boolean;
    down?: boolean;
    inspired?: boolean;
    hp?: number;
    temp?: number;
    onhealth: () => void;
    oninspect: (title: string) => void;
  } = $props();

  const stats = [
    { icon: 'armor', label: 'CA', short: 'CA', fullLabel: 'Classe Armatura', value: '16' },
    { icon: 'initiative', label: 'Iniziativa', short: 'INI', fullLabel: 'Iniziativa', value: '+2' },
    { icon: 'speed', label: 'Velocità', short: 'VEL', fullLabel: 'Velocità', value: '9', unit: 'm' },
  ] satisfies { icon: IconName; label: string; short: string; fullLabel: string; value: string; unit?: string }[];

  let current = $derived(hp ?? (down ? 0 : 38));
  let temporary = $derived(temp ?? (down ? 0 : 5));
  const maximum = 45;
</script>

<section class="hero" class:compact class:down aria-label="Scheda di Iria Valcorvo">
  <div class="hero-content">
    <div class="identity">
      <div class="portrait" aria-hidden="true">
        <img src={portraitUrl} alt="" width="360" height="480" />
      </div>
      <div class="identity-copy">
        <div class="name-row">
          <h1>Iria Valcorvo</h1>
          <button
            class="inspiration"
            class:inspired
            type="button"
            aria-label={inspired ? 'Ispirazione eroica disponibile' : 'Ispirazione eroica esaurita'}
            aria-haspopup="dialog"
            title="Ispirazione eroica"
            onclick={() => oninspect('Ispirazione eroica')}
          >
            <Icon name="inspiration" size={20} filled={inspired} />
          </button>
        </div>
        {#if !compact}<p>Elfa alta <span aria-hidden="true">·</span> Druida del Circolo della Luna <span aria-hidden="true">·</span> Livello 5</p>{/if}
      </div>
    </div>

    <button
      class="health"
      type="button"
      aria-haspopup="dialog"
      aria-label={`Gestisci punti ferita. ${current} su ${maximum}${temporary ? `, più ${temporary} temporanei` : ''}.`}
      onclick={onhealth}
    >
      <span class="health-main">
        <span class="health-label"><Icon name="heart" size={16} /> {compact ? 'PF' : 'Punti ferita'}</span>
        <span class="health-total"><strong>{current}</strong><span> / {maximum}</span></span>
        {#if temporary}
          <span class="temporary" title="Punti ferita temporanei">
            <b>+{temporary}</b> <span class="temporary-label">{compact ? 'temp.' : 'temporanei'}</span>
          </span>
        {/if}
      </span>
      <span class="health-action">
        {#if !compact}<span>Gestisci PF</span>{/if}
        <Icon name="chevron-right" size={18} />
      </span>
      <span class="meter" aria-hidden="true">
        <span style:width={`${current / maximum * 100}%`}></span>
      </span>
    </button>

    <dl class="stats">
      {#each stats as stat (stat.icon)}
        <div>
          <dt aria-label={stat.fullLabel}>
            <Icon name={stat.icon} size={16} />
            <span class="stat-label" title={stat.fullLabel}>{stat.label}</span>
            <span class="stat-short" title={stat.fullLabel}>{stat.short}</span>
          </dt>
          <dd>{stat.value}{#if stat.unit}<small>{stat.unit}</small>{/if}</dd>
        </div>
      {/each}
    </dl>

    <EffectHud {compact} {down} {oninspect} />
  </div>
</section>

<style>
  .hero {
    container: companion / inline-size;
    min-inline-size: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-panel);
    background: var(--surface);
  }

  .hero-content {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    grid-template-areas: "identity" "health" "stats" "effects";
    gap: var(--space-4);
    padding: var(--space-4);
  }

  .identity {
    grid-area: identity;
    display: grid;
    grid-template-columns: var(--space-20) minmax(0, 1fr);
    align-items: center;
    gap: var(--space-4);
    min-inline-size: 0;
  }

  .portrait {
    position: relative;
    aspect-ratio: 3 / 4;
    padding: var(--space-1);
    border: 1px solid color-mix(in srgb, var(--accent) 56%, var(--border));
    border-radius: var(--radius-control);
    background: var(--raised);
  }

  .portrait img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
    object-position: 50% 40%;
    border-radius: 2px;
  }

  .down .portrait img { filter: saturate(.65); }

  .name-row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  h1 {
    min-inline-size: 0;
    margin: 0;
    color: var(--ink);
    font: clamp(2rem, 3.8cqi, 2.5rem)/var(--heading-line-height) var(--heading);
    letter-spacing: -.025em;
    overflow-wrap: anywhere;
  }

  .identity p {
    margin: var(--space-2) 0 0;
    color: var(--muted);
    font: var(--label-size)/var(--label-line-height) var(--sans);
    text-wrap: pretty;
  }

  .inspiration {
    display: grid;
    flex: none;
    place-items: center;
    inline-size: var(--control-min);
    block-size: var(--control-min);
    padding: 0;
    border: 0;
    border-radius: var(--radius-control);
    color: var(--muted);
    background: transparent;
  }

  .inspiration:is(:hover, .inspired) {
    color: var(--accent);
  }

  .inspiration:hover { background: var(--raised); }

  .health {
    grid-area: health;
    min-height: var(--control-min);
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    gap: var(--space-2) var(--space-3);
    padding: var(--space-3);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-control);
    background: var(--bg);
    color: var(--ink);
    text-align: start;
  }

  .health:hover {
    border-color: var(--accent);
    background: var(--raised);
  }

  .health-main {
    display: flex;
    min-inline-size: 0;
    flex-wrap: wrap;
    align-items: baseline;
    gap: var(--space-1) var(--space-2);
  }

  .health-label,
  .temporary,
  .health-action {
    font: var(--weight-semibold) var(--caption-size)/var(--caption-line-height) var(--sans);
  }

  .health-label,
  .health-action {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
  }

  .health-label { color: var(--heal); flex-basis: 100%; }
  .down .health-label { color: var(--danger); }

  .health-total {
    color: var(--muted);
    font: var(--label-size)/1 var(--sans);
    font-variant-numeric: var(--numeric);
    white-space: nowrap;
  }

  .health-total strong {
    color: var(--ink);
    font-size: var(--stat-size);
    font-weight: var(--weight-semibold);
  }

  .temporary {
    color: var(--magic);
    white-space: nowrap;
  }

  .health-action {
    color: var(--accent);
    text-align: end;
    white-space: nowrap;
  }

  .meter {
    grid-column: 1 / -1;
    display: block;
    height: var(--space-1);
    border-radius: var(--radius-control);
    background: var(--border);
  }

  .meter span {
    display: block;
    height: 100%;
    border-radius: inherit;
    background: var(--heal);
  }

  .stats {
    grid-area: stats;
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    margin: 0;
    border-block: 1px solid var(--border);
  }

  .stats > div {
    display: flex;
    justify-content: center;
    align-items: baseline;
    flex-wrap: wrap;
    gap: var(--space-1) var(--space-2);
    padding: var(--space-2) var(--space-1);
  }

  .stats > div + div { border-inline-start: 1px solid var(--border); }

  dt {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    color: var(--muted);
    font-size: var(--caption-size);
  }

  dt :global(svg) { color: var(--accent); }

  .stat-short { display: none; }

  dd {
    margin: 0;
    color: var(--ink);
    font-size: var(--control-size);
    font-weight: var(--weight-semibold);
    font-variant-numeric: var(--numeric);
    white-space: nowrap;
  }

  dd small {
    margin-inline-start: var(--space-1);
    color: var(--muted);
    font-size: var(--caption-size);
  }

  .compact .hero-content {
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    grid-template-areas: "identity health" "stats effects";
    align-items: center;
  }

  .compact .identity {
    grid-template-columns: var(--space-10) minmax(0, 1fr);
    gap: var(--space-2);
  }

  .compact .portrait { padding: 0; }
  .compact .portrait img { border-radius: inherit; }

  .compact h1 { font-size: var(--subsection-size); }

  .compact .inspiration {
    inline-size: var(--space-8);
    block-size: var(--space-8);
  }

  .compact .health {
    padding: var(--space-2);
    gap: var(--space-1);
  }

  .compact .health-label { flex-basis: auto; }
  .compact .health-total strong { font-size: var(--control-size); }
  .compact .stats > div { padding: var(--space-1); }

  @container companion (width < 36rem) {
    .hero-content { gap: var(--space-2); padding: var(--space-3); }
    .identity { grid-template-columns: 60px minmax(0, 1fr); gap: var(--space-3); }
    h1 { font-size: 1.75rem; }
    .health { padding: var(--space-2); row-gap: var(--space-1); }
    .stats > div {
      display: grid;
      align-content: center;
      justify-items: center;
      padding-block: var(--space-1);
    }
    dt, dd { line-height: 1.2; }

    .compact .name-row { gap: 0; justify-content: flex-start; }
    .compact .stat-label,
    .compact dt :global(svg) { display: none; }
    .compact .stat-short { display: inline; }
    .compact .health-label :global(svg),
    .compact .temporary-label { display: none; }
    .compact .stats { border-block: 0; }
  }

  @container companion (width < 25rem) {
    .compact .identity {
      grid-template-columns: var(--space-7) minmax(0, 1fr);
      gap: var(--space-1);
    }

    .compact .name-row {
      position: relative;
      display: block;
      padding-inline-end: var(--space-8);
    }

    .compact .inspiration {
      position: absolute;
      inset-inline-end: 0;
      inset-block-start: 50%;
      translate: 0 -50%;
    }
  }

  @container companion (width < 20rem) {
    .compact .identity { display: block; }
    .compact .portrait { display: none; }
  }

  @container companion (width < 19rem) {
    .hero:not(.compact) .health-action span { display: none; }
  }

  @container companion (min-width: 36rem) {
    .hero-content {
      grid-template-columns: minmax(0, 1.15fr) minmax(0, 1fr);
      grid-template-areas: "identity health" "identity stats" "identity effects";
      align-items: center;
      padding: var(--space-4);
    }

    .identity { grid-template-columns: 96px minmax(0, 1fr); }
    .health { padding: var(--space-3); }
    .identity p { max-inline-size: 32ch; }
    .health-main { column-gap: var(--space-3); }
    .stats > div { display: grid; align-content: center; justify-items: center; }
    dd { font-size: var(--subsection-size); }
    .compact dd { font-size: var(--control-size); }
  }

  @container companion (min-width: 50rem) {
    .hero:not(.compact) .hero-content {
      grid-template-columns: 104px minmax(0, 1.14fr) minmax(0, .95fr) minmax(0, .85fr);
      grid-template-areas: "portrait identity health stats" "portrait effects health stats";
      grid-template-rows: 1fr auto;
      align-items: center;
      gap: var(--space-3) var(--space-5);
    }

    .hero:not(.compact) .identity { display: contents; }
    .hero:not(.compact) .portrait { grid-area: portrait; width: 100%; }
    .hero:not(.compact) .identity-copy { grid-area: identity; align-self: end; }
    .hero:not(.compact) .identity p { margin-block-start: var(--space-1); }
    .hero:not(.compact) .stats { border-block: 0; border-inline-start: 1px solid var(--border); }
    .hero:not(.compact) dd { font-size: 1.5rem; }

    .compact .hero-content {
      grid-template-areas: "identity health stats effects";
      grid-template-columns: minmax(max-content, 1fr) minmax(9rem, 1fr) minmax(max-content, 1.3fr) minmax(max-content, 1fr);
    }

    .compact .stats { border-block: 0; }
    .compact .stats > div { display: flex; }
  }

  @media (pointer: coarse) {
    .compact .inspiration {
      inline-size: var(--control-min);
      block-size: var(--control-min);
    }
  }

  @media (forced-colors: active) {
    .meter { border: 1px solid CanvasText; }
    .meter span { forced-color-adjust: none; background: Highlight; }
  }
</style>
