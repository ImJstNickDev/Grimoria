<script lang="ts">
  import Icon, { type IconName } from '../../src/ui/Icon.svelte';

  let { successes = 2, failures = 1, oninspect }: {
    successes?: number;
    failures?: number;
    oninspect: (title: string) => void;
  } = $props();
  const id = $props.id();
  const title = 'Tiri salvezza contro morte';

  const tracks = $derived([
    { label: 'Successi', marked: successes, icon: 'check' as IconName, result: 'success' },
    { label: 'Fallimenti', marked: failures, icon: 'x' as IconName, result: 'failure' },
  ]);
</script>

<section class="life-state" aria-labelledby={id}>
  <header>
    <div class="emblem"><Icon name="death-save" size={24} /></div>
    <div>
      <span class="state">A 0 PF</span>
      <h2 id={id}>{title}</h2>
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
                {#if marker <= track.marked}<Icon name={track.icon} size={14} />{/if}
              </span>
            {/each}
          </span>
          <strong>{track.marked}/3</strong>
        </dd>
      </div>
    {/each}
  </dl>

  <button class="shell-button" type="button" aria-haspopup="dialog" onclick={() => oninspect(title)}>
    Registra tiro salvezza <Icon name="chevron-right" size={16} />
  </button>
</section>

<style>
  .life-state {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-4) var(--space-6);
    padding: var(--space-4);
    border: 1px solid color-mix(in srgb, var(--danger) 50%, var(--border));
    border-inline-start: var(--space-1) solid var(--danger);
    border-radius: var(--radius-panel);
    background: color-mix(in srgb, var(--danger) 7%, var(--surface));
  }

  header {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    flex: 1 1 16rem;
  }

  .emblem {
    display: grid;
    flex: none;
    place-items: center;
    inline-size: var(--control-min);
    block-size: var(--control-min);
    border: 1px solid color-mix(in srgb, var(--danger) 58%, var(--border));
    border-radius: var(--radius-control);
    color: var(--danger);
  }

  .state {
    color: var(--danger);
    font: var(--weight-semibold) var(--caption-size)/var(--caption-line-height) var(--sans);
  }

  h2 {
    margin: 0;
    color: var(--ink);
    font: var(--subsection-size)/var(--subsection-line-height) var(--heading);
  }

  dl {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-3) var(--space-5);
    margin: 0;
  }

  dt {
    color: var(--muted);
    font-size: var(--caption-size);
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
    font-size: var(--label-size);
    font-variant-numeric: var(--numeric);
  }

  dd strong { padding-inline-start: var(--space-1); }

  .pips span {
    display: grid;
    place-items: center;
    inline-size: var(--space-5);
    block-size: var(--space-5);
    border: 1px solid var(--border-strong);
    border-radius: 50%;
    color: var(--success);
  }

  .pips .marked {
    border-color: currentColor;
    background: color-mix(in srgb, var(--success) 16%, var(--surface));
  }

  .failure .pips .marked {
    color: var(--danger);
    background: color-mix(in srgb, var(--danger) 16%, var(--surface));
  }

  button.shell-button {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    min-block-size: var(--control-min);
    margin-inline-start: auto;
  }

  @media (max-width: 36rem) {
    button.shell-button { margin-inline-start: 0; }
  }
</style>
