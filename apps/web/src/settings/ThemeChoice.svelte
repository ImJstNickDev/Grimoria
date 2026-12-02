<script lang="ts">
  import { onMount } from 'svelte';

  type Theme = 'dark' | 'light';
  const id = $props.id();
  let { inMasthead = false }: { inMasthead?: boolean } = $props();
  const appearance = typeof window === 'undefined' ? undefined :
    (window as Window & { grimoriaAppearance?: { setTheme(theme: Theme): void } }).grimoriaAppearance;
  let theme = $state(currentTheme());

  function currentTheme(): Theme {
    return typeof document !== 'undefined' && document.documentElement.dataset.theme === 'light' ? 'light' : 'dark';
  }

  onMount(() => {
    const refresh = () => theme = currentTheme();
    window.addEventListener('grimoria:theme-change', refresh);
    refresh();
    return () => window.removeEventListener('grimoria:theme-change', refresh);
  });
</script>

<div class="theme-choice" class:masthead-choice={inMasthead}>
  <label for={id}>Tema</label>
  <select {id} value={theme} disabled={!appearance} onchange={(event) => {
    const selected = event.currentTarget.value;
    if (selected === 'dark' || selected === 'light') appearance?.setTheme(selected);
  }}>
    <option value="dark">Shadowfell</option>
    <option value="light">Celestia</option>
  </select>
</div>

<style>
  .theme-choice {
    display: grid;
    gap: min(var(--density-gap, .55rem), .55rem);
    width: fit-content;
    max-width: 100%;
    color: var(--muted);
  }

  .masthead-choice {
    display: flex;
    align-items: center;
    gap: .45rem;
    font: 600 .87rem/1.35 var(--sans);
  }

  select {
    min-width: 0;
    min-height: var(--control-min, 2.75rem);
    padding: var(--density-padding, .5rem) .65rem;
    border: 1px solid var(--border-strong, var(--border));
    border-radius: var(--radius-control, .375rem);
    color: var(--ink);
    background: var(--bg);
    font: inherit;
  }
</style>
