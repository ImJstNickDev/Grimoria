<script lang="ts">
  import ConstellationStar from './ConstellationStar.svelte';

  let bounds = $state<DOMRectReadOnly>();
  let height = $derived(bounds?.width ? 300 * bounds.height / bounds.width : 366);
</script>

<svg bind:contentRect={bounds} viewBox={`0 0 300 ${height}`} aria-hidden="true" fill="none" stroke="currentColor">
  <path class="outer" d={`M18 45Q8 31 25 19L58 12H112L150 5L188 12H242L275 19Q292 31 282 45
    L282 ${height - 38}Q290 ${height - 25} 275 ${height - 17}L242 ${height - 10}H58L25 ${height - 17}Q10 ${height - 25} 18 ${height - 38}Z`}/>
  {#each ['translate(26 39)', 'translate(274 39) scale(-1 1)'] as transform}
    <g {transform}>
      <path class="moon" d="M5 -12A14 14 0 1 0 5 12A11 11 0 0 1 5 -12Z"/>
      <ConstellationStar x={4} y={-3} radius={3}/>
    </g>
  {/each}
  <path stroke-width=".8" stroke-opacity=".55" d={`M28 62V${height - 40} M272 62V${height - 40}
    M62 20H115L150 13L185 20H238 M62 ${height - 18}H238`}/>
  <ConstellationStar x={150} y={11} radius={6}/>
  <ConstellationStar x={150} y={height - 13} radius={7}/>
  <ConstellationStar x={23} y={height - 23} radius={4}/>
  <ConstellationStar x={277} y={height - 23} radius={4}/>
</svg>

<style>
  svg { position: absolute; inset: 0; width: 100%; height: 100%; z-index: -1; pointer-events: none; color: var(--gold); stroke-linecap: round; stroke-linejoin: round; }
  .outer { fill: var(--surface); fill-opacity: .55; stroke-width: 1.55; }
  .moon { fill: currentColor; fill-opacity: .82; stroke-width: .85; }
  @media (prefers-contrast: more) { .outer { fill-opacity: 1; } }
</style>
