<script lang="ts">
  import Icon, { type IconName } from '../../ui/Icon.svelte';

  let {
    status = 'down',
    successes = 0,
    failures = 0,
    oninspect,
    canInspect = true,
    heading = $bindable(),
  }: {
    status?: 'down' | 'stable' | 'pending';
    successes?: number;
    failures?: number;
    oninspect: (title: string) => void;
    canInspect?: boolean;
    heading?: HTMLHeadingElement;
  } = $props();

  const id = $props.id();
  const death = 'Tiri salvezza contro morte';
  const condition = {
    down: { title: death },
    stable: { title: 'Stabilizzata', description: 'I tiri salvezza contro morte sono sospesi.' },
    pending: { title: 'Decisione del Dungeon Master', description: 'La morte definitiva richiede la conferma del Dungeon Master.' },
  };
  const tracks = $derived([
    { label: 'Successi', marked: successes, icon: 'check' as IconName, result: 'success' },
    { label: 'Fallimenti', marked: failures, icon: 'x' as IconName, result: 'failure' },
  ]);
</script>

<section class="life-state" class:stabilized={status === 'stable'} aria-labelledby={id}>
  <header>
    <div class="emblem"><Icon name="death-save" size={20} /></div>
    <div>
      <h2 id={id} tabindex="-1" bind:this={heading}>{condition[status].title}</h2>
      {#if status !== 'down'}<p>{condition[status].description}</p>{/if}
    </div>
  </header>

  <dl>
    {#each tracks as track (track.result)}
      <div class={track.result}>
        <dt>{track.label}</dt>
        <dd>
          <span class="pips" aria-hidden="true">
            {#each [1, 2, 3] as marker (marker)}
              <span class:marked={marker <= track.marked}>
                {#if marker <= track.marked}<Icon name={track.icon} size={12} />{/if}
              </span>
            {/each}
          </span>
          <strong>{track.marked}<span>/3</span></strong>
        </dd>
      </div>
    {/each}
  </dl>

  {#if status === 'down' && canInspect}
    <button class="shell-button shell-plain save" type="button" aria-haspopup="dialog"
      onclick={event => {
        event.currentTarget.focus({ preventScroll: true });
        oninspect(death);
      }}>
      Registra tiro salvezza <Icon name="chevron-right" size={16} />
    </button>
  {/if}
</section>

<style>
  .life-state {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    column-gap: clamp(var(--space-4), 2.4vw, var(--space-8));
    row-gap: var(--space-2);
    padding-block: var(--space-1) var(--space-2);
  }

  header {
    display: flex;
    align-items: baseline;
    gap: var(--space-2);
    flex: 0 1 auto;
  }

  .emblem {
    display: grid;
    align-self: start;
    flex: none;
    margin-block-start: 1px;
    color: var(--danger);
  }

  .stabilized .emblem { color: var(--muted); }

  h2 {
    margin: 0;
    color: var(--ink);
    font: var(--subsection-size)/var(--subsection-line-height) var(--heading);
  }

  p {
    margin: var(--space-1) 0 0;
    color: var(--muted);
    font-size: var(--label-size);
  }

  dl {
    display: flex;
    flex-wrap: wrap;
    column-gap: var(--space-5);
    row-gap: var(--space-2);
    margin: 0;
  }

  dt {
    color: var(--muted);
    font-size: var(--caption-size);
    line-height: var(--caption-line-height);
  }

  dd,
  .pips {
    display: flex;
    align-items: center;
    gap: var(--space-1);
  }

  dd {
    margin: var(--space-1) 0 0;
    color: var(--ink);
    font-variant-numeric: var(--numeric);
    line-height: 1;
  }

  dd strong {
    margin-inline-start: var(--space-1);
    font-size: 1rem;
    font-weight: var(--weight-semibold);
  }

  dd strong span {
    color: var(--muted);
    font-size: var(--caption-size);
    font-weight: var(--weight-regular);
  }

  .pips span {
    display: grid;
    place-items: center;
    inline-size: 1rem;
    block-size: 1rem;
    border: 1px solid var(--border-strong);
    border-radius: 50%;
  }

  .pips .marked {
    color: var(--success);
    border-color: currentColor;
  }

  .failure .pips .marked { color: var(--danger); }

  .save {
    justify-content: flex-start;
    margin-inline-start: 0;
    padding-inline: var(--space-2);
    font-size: var(--label-size);
    text-align: start;
  }

  .save :global(svg) { flex: none; }

  @media (max-width: 40rem) {
    .life-state { padding-block-end: 0; }

    header { flex-basis: 100%; }

    dl, .save {
      margin-inline-start: calc(20px + var(--space-2));
    }

    dl { column-gap: var(--space-3); }

    .save { padding-inline: 0; }
  }
</style>
