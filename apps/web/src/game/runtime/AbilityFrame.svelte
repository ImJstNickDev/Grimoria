<script lang="ts">
  let bounds = $state<DOMRectReadOnly>();
  let height = $derived(bounds?.width ? 350 * bounds.height / bounds.width : 500);
</script>

<svg bind:contentRect={bounds} viewBox={`0 0 350 ${height}`} aria-hidden="true" fill="none" stroke="currentColor">
  <path class="outer" d={`M22 14H328L336 24V${height - 14}H14V24Z`}/>
  <g stroke-width="1.5">
    <path d="M22 14L10 30V96L36 70 M328 14L340 30V96L314 70 M36 14L18 34V82L46 62 M314 14L332 34V82L304 62"/>
    <path d={`M14 228V${height - 26}L24 ${height - 16} M336 228V${height - 26}L326 ${height - 16}`}/>
    {#if height - 30 > 286}
      <path d={`M30 286V${height - 30} M320 286V${height - 30}`}/>
    {/if}
  </g>
  <path stroke-width="2" d={`M24 228H326V${height - 26}H34L24 ${height - 36}Z`}/>
</svg>

<style>
  svg { position: absolute; inset: 0; width: 100%; height: 100%; z-index: -1; pointer-events: none; color: var(--gold); stroke-linecap: round; stroke-linejoin: round; }
  .outer { fill: var(--surface); fill-opacity: .55; stroke-width: 2; }
  @media (prefers-contrast: more) { .outer { fill-opacity: 1; } }
</style>
