<script lang="ts">
  let { x, y, radius }: { x: number; y: number; radius: number } = $props();
</script>

<g transform={`translate(${x} ${y}) scale(${radius})`}>
  <path fill="currentColor" fill-opacity=".82" stroke-width={.85 / radius}
    d="M0 -1L.23 -.23L1 0L.23 .23L0 1L-.23 .23L-1 0L-.23 -.23Z"/>
  <path fill="none" stroke-opacity=".55" stroke-width={.8 / radius}
    d="M-.64 -.64L-.37 -.37M.64 -.64L.37 -.37M-.64 .64L-.37 .37M.64 .64L.37 .37"/>
</g>
