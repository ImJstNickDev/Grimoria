<script lang="ts">
  import Icon, { type IconName } from '../../src/ui/Icon.svelte';
  import type { Pool } from './capabilities';

  let { pool, current, icon = 'slot-diamond' }: { pool: Pool; current: number; icon?: IconName } = $props();
</script>

<span class="counter" class:empty={current === 0}>
  {#if pool.max <= 8}
    <span class="symbols" aria-hidden="true">
      {#each Array(pool.max) as _, i}
        <span class:available={i < current}><Icon name={icon} size={16} filled={i < current} /></span>
      {/each}
    </span>
  {:else}
    <span class="track" aria-hidden="true"><span style:width={`${(current / pool.max) * 100}%`}></span></span>
  {/if}
  <span class="quantity" aria-label={`${current} di ${pool.max} disponibili`}><strong>{current}</strong> / {pool.max}</span>
  {#if current === 0}<span class="empty-label">Esaurito</span>{/if}
</span>

<style>
  .counter, .symbols { display: inline-flex; align-items: center; gap: .14rem; }
  .counter { gap: var(--space-2); color: var(--pool-color, var(--accent)); }
  .symbols span { display: flex; color: var(--border-strong); }
  .symbols .available { color: currentColor; }
  .quantity { color: var(--muted); font-size: var(--caption-size); font-variant-numeric: var(--numeric); white-space: nowrap; }
  .quantity strong { color: var(--ink); font-size: var(--control-size); }
  .empty .quantity strong { color: var(--muted); }
  .empty-label { color: var(--muted); font-size: var(--caption-size); }
  .track { inline-size: clamp(2.75rem, 6vw, 4.25rem); block-size: .3rem; overflow: hidden; border-radius: .2rem; background: var(--border-strong); }
  .track > span { display: block; block-size: 100%; background: currentColor; }
  @media (forced-colors: active) {
    .symbols span { color: GrayText; }
    .symbols .available { color: ButtonText; }
    .track { outline: 1px solid CanvasText; }
    .track > span { background: Highlight; }
  }
</style>
