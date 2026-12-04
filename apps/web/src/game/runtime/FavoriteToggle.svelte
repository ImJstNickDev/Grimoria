<script lang="ts">
  import Star from '@lucide/svelte/icons/star';

  let { name, active, opensDetail = false, ontoggle }: {
    name: string;
    active: boolean;
    opensDetail?: boolean;
    ontoggle: (trigger: HTMLButtonElement) => void;
  } = $props();
  const showsDetail = $derived(opensDetail && active);
</script>

<button type="button" class:active aria-label={`${showsDetail ? 'Dettagli del preferito' : 'Attacco preferito'} · ${name}`}
  aria-haspopup={showsDetail ? 'dialog' : undefined} aria-pressed={showsDetail ? undefined : active}
  onclick={(event) => ontoggle(event.currentTarget)}>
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
  button.active { color: var(--accent); }
</style>
