<script module lang="ts">
  import Activity from '@lucide/svelte/icons/activity';
  import ArrowLeft from '@lucide/svelte/icons/arrow-left';
  import BookOpen from '@lucide/svelte/icons/book-open';
  import Check from '@lucide/svelte/icons/check';
  import ChevronLeft from '@lucide/svelte/icons/chevron-left';
  import ChevronRight from '@lucide/svelte/icons/chevron-right';
  import Clapperboard from '@lucide/svelte/icons/clapperboard';
  import Download from '@lucide/svelte/icons/download';
  import Eye from '@lucide/svelte/icons/eye';
  import EyeOff from '@lucide/svelte/icons/eye-off';
  import Info from '@lucide/svelte/icons/info';
  import List from '@lucide/svelte/icons/list';
  import Map from '@lucide/svelte/icons/map';
  import Menu from '@lucide/svelte/icons/menu';
  import Minus from '@lucide/svelte/icons/minus';
  import Plus from '@lucide/svelte/icons/plus';
  import Radio from '@lucide/svelte/icons/radio';
  import RefreshCw from '@lucide/svelte/icons/refresh-cw';
  import X from '@lucide/svelte/icons/x';

  const icons = {
    activity: Activity,
    'arrow-left': ArrowLeft,
    'book-open': BookOpen,
    check: Check,
    'chevron-left': ChevronLeft,
    'chevron-right': ChevronRight,
    clapperboard: Clapperboard,
    download: Download,
    eye: Eye,
    'eye-off': EyeOff,
    info: Info,
    list: List,
    map: Map,
    menu: Menu,
    minus: Minus,
    plus: Plus,
    radio: Radio,
    'refresh-cw': RefreshCw,
    x: X,
    // Grimoria's game glyphs use the same size and inherited stroke as the UI set.
    ability: ['M7 16v4m5-7v7m5-10v10', 'm4 10 5-5 4 3 6-5m-4 0h4v4'],
    currency: ['m10 3 7 3v9l-7 4-7-4V6l7-3Z', 'm19 8 2 1v9l-7 4-4-2', 'm10 7 3 4-3 4-3-4 3-4Z'],
    equipment: ['m3 8 4-4h10l4 4v12H3V8Zm0 0h18', 'M9 8v5h6V8m-3 5v2M6 17h2m8 0h2'],
    feat: ['M12 2c1 6 4 9 10 10-6 1-9 4-10 10-1-6-4-9-10-10 6-1 9-4 10-10Z', 'm12 9 3 3-3 3-3-3 3-3Z'],
    mastery: ['m8 16 8-12 5-1-1 5-10 10m-5-4 7 7M7 17l-3 3 2 2 3-3', 'm4 6 4 1 1-4m-5 3 4 6'],
    proficiency: ['m12 3 7 2v7c0 3-2 6-7 9-5-3-7-6-7-9V5l7-2Z', 'm8 12 3 3 5-6'],
    'spell-slot': ['m12 2 8 5v10l-8 5-8-5V7l8-5Z', 'M12 7c.5 3 2 4.5 5 5-3 .5-4.5 2-5 5-.5-3-2-4.5-5-5 3-.5 4.5-2 5-5Z'],
  };

  export type IconName = keyof typeof icons;
</script>

<script lang="ts">
  // Give icon-only buttons their name on the button, leaving the glyph decorative.
  let { name, size = 20 }: { name: IconName; size?: number } = $props();
  const icon = $derived(icons[name]);
</script>

{#if Array.isArray(icon)}
  <svg class="grimoria-icon" data-icon={name} width={size} height={size} viewBox="0 0 24 24"
    fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"
    aria-hidden="true" focusable="false">
    {#each icon as path}
      <path d={path} />
    {/each}
  </svg>
{:else}
  {@const Glyph = icon}
  <Glyph class="grimoria-icon" data-icon={name} {size} strokeWidth={1.75} aria-hidden="true" focusable="false" />
{/if}

<style>
  :global(svg.grimoria-icon) {
    display: inline-block;
    flex: none;
    vertical-align: -.125em;
  }
</style>
