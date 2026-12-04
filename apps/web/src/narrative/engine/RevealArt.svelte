<script lang="ts">
  let { animation = 'unfold', animate = false }: { animation?: string; animate?: boolean } = $props();
  const rays = [0, 30, 60, 90, 120, 150, 180, 210, 240, 270, 300, 330];
  const glyphs = ['M0 17V0l9 7-9 5M3 17l6-8', 'M0 2l9 7-9 8M9 0v18', 'M5 0v18M0 4l5 8 5-8', 'M0 15 9 2m-9 0 9 13M4 0v18', 'M1 0v18m0-14 8 4-8 7', 'm1 8 4-6 4 6-4 6-4-6ZM5 14v4', 'M0 3l9 5-9 6m4-14v18'];
</script>

{#if animation !== 'none'}
  <svg class="ne-reveal-art" class:ne-animate={animate} data-animation={animation} viewBox="0 0 360 172" fill="none" aria-hidden="true" focusable="false">
    <path class="ne-art-rule" d="M16 87H80m200 0h64M35 92h32m226 0h32" />
    <path class="ne-art-filigree" d="m82 87 7-5 7 5-7 5-7-5Zm182 0 7-5 7 5-7 5-7-5Z" />
    {#if animation === 'runes'}
      <g transform="translate(180 86)"><g class="ne-art-runes">
        <circle r="69" stroke-dasharray="1 6" /><circle r="55" /><circle r="38" stroke-dasharray="3 4" />
        {#each rays as angle}<path d="M-3 -63 0 -57 3 -63m-3 6v5" transform={'rotate(' + angle + ')'} />{/each}
        <path d="M0-48 41 24h-82L0-48ZM0 48-41-24h82L0 48Z" stroke-opacity=".4" />
      </g></g>
      <path class="ne-art-mark" d="M180 59c3 15 11 23 27 27-16 4-24 12-27 27-4-15-12-23-27-27 15-4 23-12 27-27Z" />
    {:else if animation === 'flip'}
      <rect x="113" y="46" width="134" height="80" rx="8" class="ne-art-fill" />
      <path d="M124 66v-9h9m94 0h9v9m0 40v9h-9m-94 0h-9v-9m10 3h92" stroke-opacity=".5" />
      {#each glyphs as glyph, index}
        <g transform={'translate(' + (129 + index * 16) + ' 77)'}>
          <path class="ne-art-glyph" style:--reveal-delay={index * 28 + 'ms'} d={glyph} />
          <path class="ne-art-stroke" style:--reveal-delay={index * 28 + 'ms'} d="M0 12h10m-9 4h8" />
        </g>
      {/each}
    {:else if animation === 'shatter'}
      <g transform="translate(180 86)"><g class="ne-art-aureole">
        <circle r="63" stroke-dasharray="1 7" stroke-opacity=".48" />
        <circle r="47" class="ne-art-fill" stroke-opacity=".56" />
        {#each rays as angle}<path d="M0-57v-11m0 7 2 2-2 2-2-2 2-2Z" transform={'rotate(' + angle + ')'} />{/each}
      </g></g>
      <path class="ne-art-mark ne-art-star" d="M180 46c1 24 15 37 40 40-25 3-39 16-40 40-1-24-15-37-40-40 25-3 39-16 40-40Z" />
      <path d="m212 45 4 7 7 3-7 3-4 7-3-7-7-3 7-3 3-7Zm-66 63 4 6 6 3-6 4-4 6-3-6-6-4 6-3 3-6Z" />
    {:else if animation === 'fade'}
      <g class="ne-art-veil">
        <path class="ne-art-fill" d="M180 26c40 15 64 42 64 60s-24 45-64 60c-40-15-64-42-64-60s24-45 64-60Z" />
        <path d="M134 86c33-37 59-37 92 0-33 37-59 37-92 0Z" />
        <path class="ne-art-mark" d="M180 58c1 16 11 25 28 28-17 3-27 12-28 28-1-16-11-25-28-28 17-3 27-12 28-28Z" />
      </g>
      <g class="ne-art-orbit"><circle cx="180" cy="86" r="53" stroke-dasharray="1 6" /><circle cx="180" cy="86" r="73" stroke-dasharray="16 12 1 12" /></g>
    {:else}
      <g class="ne-art-scroll">
        <path class="ne-art-fill" d="M137 43h93c-12 16-9 28-6 43 2 15 4 25-7 41h-88c10-15 9-28 6-43s-7-26 2-41Z" />
        <path d="M150 64h57m-56 8h43m-40 42h46" stroke-opacity=".48" />
        <path d="M137 43h93c8 2 12 8 9 16-2 5-7 8-11 7h-5m-6 61h-88c-8-1-12-8-9-15 2-5 6-7 14-7h4" />
      </g>
      <g class="ne-art-seal"><circle cx="180" cy="92" r="15" class="ne-art-fill" />
        <circle cx="180" cy="92" r="11" stroke-dasharray="1 3" />
        <path class="ne-art-mark" d="m180 84 6 8-6 8-6-8 6-8Z" />
      </g>
    {/if}
  </svg>
{/if}
