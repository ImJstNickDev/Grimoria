<script lang="ts">
  import ConstellationStar from './ConstellationStar.svelte';

  let bounds = $state<DOMRectReadOnly>();
  let height = $derived(bounds?.width ? 300 * bounds.height / bounds.width : 366);
  const offsets = [-3, 5, -5, 2];
  let nodes = $derived(Array.from({ length: Math.max(0, Math.floor((height - 39 - 52) / 31) + 1) },
    (_, i) => ({ x: offsets[i % offsets.length], y: 52 + i * 31 })));
</script>

<svg bind:contentRect={bounds} viewBox={`0 0 300 ${height}`} aria-hidden="true" fill="none" stroke="currentColor">
  <rect x="16" y="14" width="268" height={Math.max(0, height - 28)} rx="10" class="wash"/>
  {#each [false, true] as bottom}
    <g transform={bottom ? `translate(0 ${height}) scale(1 -1)` : undefined}>
      <path stroke-width="1.6" d="M16 33L28 14L88 11L150 6L212 11L272 14L284 33"/>
      <ConstellationStar x={28} y={14} radius={5}/>
      <ConstellationStar x={150} y={7} radius={7}/>
      <ConstellationStar x={272} y={14} radius={5}/>
    </g>
  {/each}
  {#each ['translate(19 0)', 'translate(281 0) scale(-1 1)'] as transform}
    <g {transform}>
      <polyline stroke-width=".8" stroke-opacity=".55" points={nodes.map(({ x, y }) => `${x},${y}`).join(' ')}/>
      {#each nodes as node, i (i)}
        {#if i % 3 === 0}<ConstellationStar {...node} radius={3.7}/>
        {:else}<circle cx={node.x} cy={node.y} r="1.6" fill="currentColor" stroke="none"/>{/if}
      {/each}
    </g>
  {/each}
</svg>

<style>
  svg { position: absolute; inset: 0; width: 100%; height: 100%; z-index: -1; pointer-events: none; color: var(--gold); stroke-linecap: round; stroke-linejoin: round; }
  .wash { fill: var(--surface); fill-opacity: .2; stroke: none; }
  @media (prefers-contrast: more) { .wash { fill-opacity: 1; } }
</style>
