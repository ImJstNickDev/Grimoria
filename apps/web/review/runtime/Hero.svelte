<script lang="ts">
  import Icon, { type IconName } from '../../src/ui/Icon.svelte';
  import { capabilityPools, classSummary, poolBalance, type Pool } from './capabilities';
  import portraitUrl from './portrait.webp';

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
    multiclass?: boolean;
    characterName?: string;
    balances?: Record<string, number>;
    canInspectHitDice?: boolean;
  } = $props();

  const stats = [
    { icon: 'armor', label: 'CA', fullLabel: 'Classe Armatura', value: '16' },
    { icon: 'initiative', label: 'INI', fullLabel: 'Iniziativa', value: '+2' },
    { icon: 'speed', label: 'Velocità', shortLabel: 'Vel.', fullLabel: 'Velocità', value: '9', unit: 'm' },
    { icon: 'size', label: 'Taglia', fullLabel: 'Taglia', value: 'Media' },
  ] satisfies {
    icon: IconName;
    label: string;
    shortLabel?: string;
    fullLabel: string;
    value: string;
    unit?: string;
  }[];

  type HitDie = Pool & { faces: NonNullable<Pool['faces']> };
  let hitDice = $derived(capabilityPools(multiclass).filter(
    (pool): pool is HitDie => pool.kind === 'die' && pool.faces !== undefined,
  ));
  let current = $derived(hp ?? (down ? 0 : 38));
  let temporary = $derived(temp ?? (down ? 0 : 5));
  const maximum = 45;
</script>

{#snippet dieMarks(faces: string, maximum: number, available: number)}
  <span class="die-type" aria-hidden="true">{faces} {available}/{maximum}</span>
  <span class="die-marks" aria-hidden="true">
    {#each Array.from({ length: maximum }) as _, index (index)}
      <span class:spent={index >= available}>
        <Icon name={faces === 'd8' ? 'hit-die-d8' : 'hit-die-d10'} size={15} filled={index < available} />
      </span>
    {/each}
  </span>
{/snippet}

<section class="hero" class:compact class:down aria-label={`Scheda di ${characterName}`}>
  <img class="portrait" src={portraitUrl} alt="" width="480" height="640" />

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
          onclick={() => oninspect('Ispirazione eroica')}
        >
          <Icon name="inspiration" size={compact ? 17 : 21} filled={inspired} />
        </button>
      </div>
      {#if !compact}
        <p class="metadata">
          <span>Elfa alta</span>
          <span>{multiclass ? classSummary(true) : 'Druida del Circolo della Luna'}</span>
          <span>Livello 5</span>
        </p>
      {/if}
    </div>

    <div class="vitals">
      <button
        class="health"
        type="button"
        aria-haspopup="dialog"
        aria-label={`Gestisci punti ferita. ${current} su ${maximum}${temporary ? `, più ${temporary} temporanei` : ''}.`}
        onclick={onhealth}
      >
        <span class="health-values">
          <strong>{current}</strong>
          <span class="maximum">/ {maximum} PF</span>
          {#if temporary}<span class="temporary" title="Punti ferita temporanei">+{temporary}</span>{/if}
        </span>
      </button>

      {#if !compact}
        <div class="hit-dice" role="group" aria-label="Dadi Vita">
          {#each hitDice as die (die.name)}
            {@const available = poolBalance(die, balances)}
            {@const description = `Dadi Vita ${die.faces}, ${available} su ${die.max}`}
            {#if canInspectHitDice}
              <button
                type="button"
                class="die-group"
                aria-label={description}
                aria-haspopup="dialog"
                title={description}
                onclick={() => oninspect(die.name)}
              >
                {@render dieMarks(die.faces, die.max, available)}
              </button>
            {:else}
              <span class="die-group" role="img" aria-label={description} title={description}>
                {@render dieMarks(die.faces, die.max, available)}
              </span>
            {/if}
          {/each}
        </div>
      {/if}
    </div>

    <dl class="stats">
      {#each stats as stat (stat.icon)}
        <div>
          <dt aria-label={stat.fullLabel} title={stat.fullLabel}>
            <Icon name={stat.icon} size={16} />
            <span class="stat-label">{stat.label}</span>
            <span class="stat-short-label">{stat.shortLabel ?? stat.label}</span>
          </dt>
          <dd>{stat.value}{#if stat.unit}<small>{stat.unit}</small>{/if}</dd>
        </div>
      {/each}
    </dl>

    <button
      type="button"
      class="effects"
      class:active={effectCount > 0}
      data-effects-trigger
      aria-haspopup="dialog"
      aria-label={`Effetti attivi, ${effectCount}`}
      title={`Effetti attivi · ${effectCount}`}
      onclick={(event) => {
        event.currentTarget.focus({ preventScroll: true });
        oneffects();
      }}
    >
      <Icon name="effects" size={compact ? 17 : 20} />
      <span>{effectCount}</span>
    </button>
  </div>
</section>

<style>
  .hero {
    position: relative;
    container: companion / inline-size;
    isolation: isolate;
    min-inline-size: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-panel);
    background: var(--surface);
  }

  .portrait {
    position: absolute;
    z-index: -1;
    inset: 0 auto 0 0;
    inline-size: clamp(10rem, 24%, 17rem);
    block-size: 100%;
    border-start-start-radius: inherit;
    border-end-start-radius: inherit;
    object-fit: cover;
    object-position: center 22%;
    mask-image: linear-gradient(to right, #000 55%, transparent);
    pointer-events: none;
  }

  .down .portrait { filter: saturate(.55); }

  .hero-content {
    display: grid;
    grid-template-columns: minmax(0, 1fr) max-content max-content;
    grid-template-areas:
      "identity identity effects"
      "vitals stats effects";
    align-items: center;
    column-gap: var(--space-5);
    row-gap: var(--space-1);
    padding: var(--space-4) var(--space-5) var(--space-4) clamp(9.25rem, 22cqi, 16rem);
  }

  .identity {
    grid-area: identity;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    column-gap: var(--space-3);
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
    max-inline-size: min(100%, 34rem);
    margin: 0;
    color: var(--ink);
    font: clamp(1.875rem, 3.2cqi, 2.5rem)/var(--heading-line-height) var(--heading);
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

  button:hover { color: var(--accent); }

  .profile {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    align-items: center;
    min-inline-size: 0;
    max-inline-size: 100%;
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
    text-decoration: underline;
    text-decoration-thickness: 1px;
    text-underline-offset: .15em;
  }

  .inspiration {
    display: grid;
    flex: none;
    place-items: center;
    inline-size: var(--control-min);
    block-size: var(--control-min);
    color: var(--muted);
  }

  .inspiration:is(:hover, .inspired) { color: var(--accent); }
  .inspiration:hover, .effects:hover { background: var(--raised); }

  .metadata {
    margin: 0;
    color: var(--muted);
    font: var(--label-size)/var(--label-line-height) var(--sans);
  }

  .metadata > span + span::before {
    margin-inline: var(--space-1);
    color: var(--accent);
    content: '·';
  }

  .vitals {
    grid-area: vitals;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0 var(--space-4);
  }

  .health {
    display: inline-grid;
    align-items: center;
    flex: none;
    min-block-size: var(--control-min);
    padding-block: var(--space-1);
    font-variant-numeric: var(--numeric);
    white-space: nowrap;
  }

  .health-values {
    display: flex;
    align-items: baseline;
    gap: var(--space-1);
  }

  .health strong {
    color: var(--heal);
    font-size: clamp(1.625rem, 3cqi, 2rem);
    font-weight: var(--weight-semibold);
    line-height: 1.18;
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
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0 var(--space-2);
    min-inline-size: 0;
  }

  .die-group {
    display: inline-flex;
    align-items: center;
    min-block-size: var(--control-min);
    gap: var(--space-1);
    padding-inline: var(--space-1);
    color: var(--accent);
  }

  button.die-group:hover { background: var(--raised); }

  .die-type {
    font: var(--weight-medium) var(--caption-size)/1 var(--sans);
    color: var(--muted);
    white-space: nowrap;
  }

  .die-marks {
    --die-mark-size: 15px;
    --die-mark-gap: var(--space-1);
    display: flex;
    flex-wrap: wrap;
    gap: var(--die-mark-gap);
    max-inline-size: calc(10 * var(--die-mark-size) + 9 * var(--die-mark-gap));
  }

  .die-marks > span { display: flex; }
  .die-marks :global(svg) { inline-size: var(--die-mark-size); block-size: var(--die-mark-size); }
  .die-marks .spent { color: var(--muted); }

  .stats {
    grid-area: stats;
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: var(--space-1) var(--space-5);
    margin: 0;
  }

  .stats > div {
    display: flex;
    align-items: center;
    gap: var(--space-1);
  }

  dt {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    color: var(--muted);
    font-size: var(--caption-size);
    white-space: nowrap;
  }

  dt :global(svg) { color: var(--accent); }
  .stat-short-label { display: none; }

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

  .effects {
    grid-area: effects;
    justify-self: end;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-1);
    min-inline-size: var(--control-min);
    min-block-size: var(--control-min);
    padding-inline: var(--space-1);
    color: var(--muted);
    font: var(--weight-semibold) var(--label-size)/1 var(--sans);
    font-variant-numeric: var(--numeric);
  }

  .effects.active { color: var(--concentration); }

  .compact .portrait {
    inline-size: 6rem;
    object-position: center 24%;
    mask-image: linear-gradient(to right, #000 48%, transparent);
  }

  .compact .hero-content {
    grid-template-columns: minmax(0, max-content) max-content minmax(max-content, 1fr) max-content;
    grid-template-areas: "identity vitals stats effects";
    min-block-size: 3.5rem;
    padding: var(--space-1) var(--space-3) var(--space-1) 5.25rem;
  }

  .compact h1 {
    max-inline-size: min(28cqi, 25rem);
    font-size: var(--subsection-size);
  }

  .compact .profile-name {
    display: block;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .compact .stats { justify-content: flex-end; }
  .compact .health strong { font-size: var(--subsection-size); }
  .compact .maximum, .compact .temporary { font-size: var(--caption-size); }

  @container companion (width < 62rem) {
    .hero-content {
      grid-template-columns: minmax(0, 1fr) max-content;
      grid-template-areas:
        "identity effects"
        "vitals effects"
        "stats effects";
    }

    .stats { justify-content: flex-start; }
  }

  @container companion (width < 56rem) {
    .compact .hero-content { column-gap: var(--space-2); padding-inline-start: 4.25rem; }
    .compact .stats { justify-content: flex-start; column-gap: var(--space-2); }
    .compact .stat-label { display: none; }
  }

  @container companion (width < 39rem) {
    .hero-content {
      padding-inline: clamp(5.5rem, 22cqi, 8.5rem) var(--space-2);
      column-gap: var(--space-2);
    }

    .portrait {
      inline-size: clamp(6.75rem, 28cqi, 11rem);
      object-position: 55% 22%;
    }

    .stats { column-gap: var(--space-3); }
  }

  @container companion (width < 36.75rem) {
    .compact .hero-content {
      grid-template-columns: minmax(0, 1fr) auto max-content;
      grid-template-areas:
        "identity vitals vitals"
        "stats stats effects";
      padding-inline: var(--space-2);
    }

    .compact .portrait {
      inline-size: 3.85rem;
      block-size: 3.5rem;
      mask-image: linear-gradient(to right, #000 28%, transparent), linear-gradient(#000 65%, transparent);
      mask-composite: intersect;
    }

    .compact .identity { padding-inline-start: clamp(1.125rem, 6cqi, 2rem); }
    .compact h1 { max-inline-size: 100%; font-size: clamp(1rem, 4.7cqi, 1.25rem); }
    .compact .name-row { inline-size: 100%; gap: 0; }
    .compact .inspiration { inline-size: 2.25rem; }
    .compact .vitals { justify-self: end; }
    .compact .stats { justify-content: space-between; }
    .compact dt :global(svg) { display: none; }
    .compact .stat-short-label { display: inline; }
  }

  @container companion (width < 27rem) {
    .hero-content {
      grid-template-columns: minmax(0, 1fr) max-content;
      grid-template-areas:
        "identity identity"
        "vitals vitals"
        "stats effects";
      padding: var(--space-3) var(--space-2) var(--space-2) var(--space-3);
    }

    .portrait {
      inline-size: clamp(6rem, 36cqi, 8.5rem);
      block-size: min(7rem, 100%);
      mask-image: linear-gradient(to right, #000 48%, transparent), linear-gradient(#000 58%, transparent);
      mask-composite: intersect;
    }

    .hero-content > .identity { padding-inline-start: clamp(4.5rem, 27cqi, 6rem); }
    h1 { font-size: clamp(1.35rem, 6.6cqi, 1.875rem); }
    .metadata { font-size: var(--caption-size); }
    .vitals { column-gap: var(--space-2); }
    .hit-dice { column-gap: var(--space-1); }
    .die-group { min-block-size: var(--space-8); }
    .die-marks { --die-mark-size: 13px; --die-mark-gap: .125rem; }
    .stat-label { display: none; }

    .compact .hero-content { padding: var(--space-1) var(--space-2); }
    .compact .hero-content > .identity { padding-inline-start: clamp(1.125rem, 6cqi, 2rem); }
    .compact .stats { column-gap: var(--space-1); }
  }

  @container companion (width < 19rem) {
    .stats { column-gap: var(--space-1); }
    .compact .stats { column-gap: .125rem; }
    .stats > div { gap: .125rem; }
    .stats dd { font-size: var(--label-size); }
  }

  @media (pointer: coarse) {
    .compact .inspiration { inline-size: var(--control-min); }
    button.die-group { min-block-size: var(--control-min); }
  }
</style>
