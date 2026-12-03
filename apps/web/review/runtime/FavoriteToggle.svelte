<script lang="ts">
  import Star from '@lucide/svelte/icons/star';

  let { name, active, ontoggle }: { name: string; active: boolean; ontoggle: () => void } = $props();
</script>

<button type="button" aria-label={`Attacco preferito · ${name}`} aria-pressed={active} onclick={ontoggle}>
  <Star size={18} fill={active ? 'currentColor' : 'none'} aria-hidden="true" />
</button>

<style>
  button {
    display: grid;
    place-items: center;
    inline-size: var(--control-min);
    block-size: var(--control-min);
    border: 1px solid transparent;
    border-radius: var(--radius-control);
    padding: 0;
    color: var(--muted);
    background: transparent;
  }
  button:hover { border-color: var(--border-strong); color: var(--accent); background: var(--raised); }
  button[aria-pressed='true'] { color: var(--accent); }
</style>
