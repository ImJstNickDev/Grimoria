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
    // Game glyphs share the UI set's stroke. Silhouettes opt in to the filled variant.
    ability: ['M7 16v4m5-7v7m5-10v10', 'm4 10 5-5 4 3 6-5m-4 0h4v4'],
    currency: ['m10 3 7 3v9l-7 4-7-4V6l7-3Z', 'm19 8 2 1v9l-7 4-4-2', 'm10 7 3 4-3 4-3-4 3-4Z'],
    equipment: ['m3 8 4-4h10l4 4v12H3V8Zm0 0h18', 'M9 8v5h6V8m-3 5v2M6 17h2m8 0h2'],
    feat: ['M12 2c1 6 4 9 10 10-6 1-9 4-10 10-1-6-4-9-10-10 6-1 9-4 10-10Z', 'm12 9 3 3-3 3-3-3 3-3Z'],
    mastery: ['m8 16 8-12 5-1-1 5-10 10m-5-4 7 7M7 17l-3 3 2 2 3-3', 'm4 6 4 1 1-4m-5 3 4 6'],
    proficiency: ['m12 3 7 2v7c0 3-2 6-7 9-5-3-7-6-7-9V5l7-2Z', 'm8 12 3 3 5-6'],
    'spell-slot': ['m12 2 8 5v10l-8 5-8-5V7l8-5Z', 'M12 7c.5 3 2 4.5 5 5-3 .5-4.5 2-5 5-.5-3-2-4.5-5-5 3-.5 4.5-2 5-5Z'],
    heart: [{ silhouette: 'M12 20 4.7 12.8C.1 8.3 6.5 2.3 10.6 6.6L12 8l1.4-1.4c4.1-4.3 10.5 1.7 5.9 6.2L12 20Z' }],
    armor: [
      'm4 5 4-2 4 2 4-2 4 2-2 5v9l-6 2-6-2v-9L4 5Z',
      'm8 3 1 5 3 2 3-2 1-5M6 15l6 2 6-2',
    ],
    initiative: ['m10 11 2-8 2 8 7 6-9-2-9 2 7-6Z', 'm9 20 3-2 3 2'],
    speed: ['M3 16h6l6-11 3 2-2 5 5 3v4H9m-6 0h3m-2-8h5'],
    size: [
      'M4 9V5h4m8 0h4v4m0 6v4h-4m-8 0H4v-4',
      'M12 8a2 2 0 1 0 0 4 2 2 0 0 0 0-4Zm-3 9v-1a3 3 0 0 1 6 0v1',
    ],
    inspiration: [{ silhouette: 'M12 3 14.5 9.5 21 12 14.5 14.5 12 21 9.5 14.5 3 12 9.5 9.5 12 3Z' }],
    effects: [
      'M14 2.5c-1.6 3.2-.3 5.3 1.6 7.7 2.1 2.6 2.1 6-1.2 7.8 1.1-3-.8-4.1-1.8-6.1-.2 1.9-2.6 3.2-2 5.8-3.1-1.3-4-4.4-2.4-7.5.6-1.2 1.3-2.1 1.5-3.8.8.9 1.1 1.8 1 2.7C11.1 6.4 11.6 4.2 14 2.5Z',
      'M3.3 14.5c.1 2.9 3.9 5.3 8.7 5.3s8.6-2.4 8.7-5.3M7 20.3c1.3.8 3.1 1.2 5 1.2s3.7-.4 5-1.2',
    ],
    concentration: [
      'M9 4H4v5m11-5h5v5M4 15v5h5m11-5v5h-5',
      { silhouette: 'm12 7 5 5-5 5-5-5 5-5Z' },
    ],
    'death-save': [{ silhouette: 'M6 21V9a6 6 0 0 1 12 0v12H6Zm6-6 3-3-3-3-3 3 3 3Z' }],
    'damage-generic': ['m12 3 2 5 5-2-2 5 4 3-5 1v5l-4-3-4 3v-5l-5-1 4-3-2-5 5 2 2-5Z'],
    'damage-acid': [
      'M9 3h6m-5 0v6l-5 8a2 2 0 0 0 2 3h10a2 2 0 0 0 2-3l-5-8V3',
      'M7 14c2-2 4 2 6 0 1-.7 2-.7 4 0m-5 3h.1',
    ],
    'damage-bludgeoning': ['m4 7 6-4 5 1 3 5-6 4-5-1-3-5Zm9 6 5 8 3-2-5-8M7 5l5 8'],
    'damage-force': ['M3 12h10m-3-3 3 3-3 3m4-8 5 5-5 5M5 7h3m-3 10h3'],
    'damage-cold': [
      'M12 3v18M4 7.5l16 9m-16 0 16-9',
      'M9.5 5.5 12 8l2.5-2.5m-5 13L12 16l2.5 2.5',
      'M4.6 10.6l3.4-.9-.9-3.4m9.8 11.4-.9-3.4 3.4-.9m-14.8 0 3.4.9-.9 3.4m9.8-11.4-.9 3.4 3.4.9',
    ],
    'damage-fire': [
      'M12 3c1 4 5 5 4 9 2-.5 2-2 2-2 4 5 1 11-6 11-6 0-9-5-6-10 1 1 1 2 3 2-1-4 1-7 3-10Z',
      'M10 19c-1-2 .5-4 2-5 1.5 1 3 3 2 5',
    ],
    'damage-lightning': ['M13 3 5 14h6l-1 7 9-11h-7l1-7Z'],
    'damage-necrotic': [
      'M7 16c-2-1-3-3-3-5a8 8 0 0 1 16 0c0 2-1 4-3 5v4H7v-4Z',
      'M8 11h1m6 0h1m-4 2v1m-2 6v-3m4 3v-3',
    ],
    'damage-piercing': ['m5 19 10-10m-2-2 7-3-3 7-4-4ZM4 16l4 4'],
    'damage-psychic': [
      'M12 5c-1-3-6-2-6 1-3 1-3 4-1 6-2 2-1 5 1 6 0 3 5 4 6 1 1 3 6 2 6-1 2-1 3-4 1-6 2-2 2-5-1-6 0-3-5-4-6-1v14',
      'm8 7 1 3-2 2m9-5-1 3 2 2m-9 4 1-1m7 1-1-1',
    ],
    'damage-radiant': [
      'm12 7 5 5-5 5-5-5 5-5Z',
      'M12 2v2m0 16v2M2 12h2m16 0h2M4.9 4.9l1.4 1.4m11.4 11.4 1.4 1.4m0-14.2-1.4 1.4M6.3 17.7l-1.4 1.4',
    ],
    'damage-slashing': ['m6 19-2-2 3-3m-2-2 7 7M8 15 19 4l1 4-9 10m-7 1 1 1'],
    'damage-thunder': ['M3 10h3l4-4v12l-4-4H3v-4Zm10-1a4 4 0 0 1 0 6m3-9a8 8 0 0 1 0 12m3-15a12 12 0 0 1 0 18'],
    'damage-poison': [
      'M12 3c3 4 6 7 6 11a6 6 0 0 1-12 0c0-4 3-7 6-11Z',
      'm10 12 4 4m0-4-4 4',
    ],
    'wild-shape': [
      { silhouette: 'M12 12c-2 0-3 3-5 4a3 3 0 0 0 2 5c1 0 2-1 3-1s2 1 3 1a3 3 0 0 0 2-5c-2-1-3-4-5-4Z' },
      { silhouette: 'M6 10c1 3-2 4-3 1s2-4 3-1Zm4-4c.5 3-2.5 4-3 1s2.5-4 3-1Zm4 0c.5-3 3.5-2 3 1s-3.5 2-3-1Zm4 4c1-3 4-2 3 1s-4 2-3-1Z' },
    ],
    'hit-die-d6': ['m12 2 9 5v10l-9 5-9-5V7Z', { silhouette: 'm4 8 8 4 8-4v8l-8 4-8-4Z' }, 'M12 12v8'],
    'hit-die-d12': ['m12 2 9 6v8l-9 6-9-6V8Z', { silhouette: 'm12 6 6 4-2 7H8l-2-7Z' }],
    'hit-die-d8': ['m12 3 8 5v8l-8 5-8-5V8l8-5Z', { silhouette: 'm12 6 6 10H6l6-10Z' }],
    'hit-die-d10': [
      'M12 2 21 9l-2 7-7 6-7-6-2-7 9-7Z',
      { silhouette: 'm12 4 6 7-6 7-6-7 6-7Z' },
    ],
    'slot-diamond': [{ silhouette: 'm12 3 8 9-8 9-8-9 8-9Z' }],
    'rest-short': ['M4 9h12v5a4 4 0 0 1-4 4H8a4 4 0 0 1-4-4V9Zm12 1h2a2 2 0 0 1 0 4h-2M3 21h15M8 6c-2-1 2-2 0-3m5 3c-2-1 2-2 0-3'],
    'rest-long': ['M15 3a9 9 0 1 0 6 12 8 8 0 0 1-6-12Z', 'M20 5v4m-2-2h4'],
    darkvision: ['M2.5 12c5-8 14-8 19 0-5 8-14 8-19 0Z', 'M13 8.5a3.7 3.7 0 1 0 2.5 5.2A3.5 3.5 0 0 1 13 8.5Z'],
  };

  export type IconName = keyof typeof icons;
</script>

<script lang="ts">
  // Give icon-only buttons their name on the button, leaving the glyph decorative.
  let { name, size = 20, filled = false }: { name: IconName; size?: number; filled?: boolean } = $props();
  const icon = $derived(icons[name]);
</script>

{#if Array.isArray(icon)}
  <svg class="grimoria-icon" data-icon={name} width={size} height={size} viewBox="0 0 24 24"
    fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"
    aria-hidden="true" focusable="false">
    {#each icon as path}
      {#if typeof path === 'string'}
        <path d={path} />
      {:else}
        <path d={path.silhouette} fill={filled ? 'currentColor' : 'none'} fill-rule="evenodd" />
      {/if}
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
