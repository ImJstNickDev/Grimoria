<script lang="ts">
  import type { CombatSession } from './session.svelte';
  let { session, onresolved }: { session: CombatSession; onresolved?: () => void } = $props();
</script>

{#if session.error}
  <div class="shell-alert combat-problem">
    <p role="alert">{session.error}</p>
    {#if session.uncertain || !session.view}
      <button class="shell-button" type="button" disabled={session.busy} onclick={async () => {
        if (await session.retry()) onresolved?.();
      }}>{session.uncertain ? 'Verifica l’operazione' : 'Ricarica il combattimento'}</button>
    {/if}
  </div>
{/if}

<style>
  .combat-problem p { margin: 0; }
  .combat-problem button { margin-block-start: .35rem; }
</style>
