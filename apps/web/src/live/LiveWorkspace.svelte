<script lang="ts">
  import NotificationComposer from './NotificationComposer.svelte';
  import type { LiveClient, LiveState } from './client';

  interface Props {
    campaignId: string;
    isDungeonMaster: boolean | undefined;
    players: { id: string; name: string }[];
    visible: boolean;
    live: LiveClient;
    state?: LiveState;
  }

  let { campaignId, isDungeonMaster, players, visible, live, state: liveState }: Props = $props();
  let composerSession = $state<string | null>(null);
  const scope = $derived(liveState?.campaignId === campaignId ? liveState : undefined);
  const ready = $derived(scope?.status === 'ready');
  const currentSession = $derived(ready ? scope?.sessionId : null);
  const onlinePlayers = $derived(scope?.onlinePlayers ?? null);
  const onlineIds = $derived(new Set(onlinePlayers?.map(player => player.accountId)));
  const statusLabel = $derived.by(() => {
    switch (scope?.status) {
      case 'ready': return 'Diretta sincronizzata';
      case 'reconnecting': return 'Riconnessione alla diretta…';
      case 'synchronizing': return 'Verifica della diretta…';
      case 'revoked': return 'Accesso alla campagna revocato';
      default: return 'Collegamento alla diretta…';
    }
  });

  $effect(() => {
    if (isDungeonMaster === false || scope?.status === 'revoked') composerSession = null;
    else if (ready && isDungeonMaster) composerSession = currentSession ?? null;
  });
</script>

<section class="live-workspace" hidden={!visible} aria-label="Diretta della campagna">
  <p class="live-status" class:ready role="status">{statusLabel}</p>

  {#if ready && currentSession && isDungeonMaster}
    <section class="campaign-panel live-panel" aria-label="Presenza dei giocatori">
      <h3>Presenza dei giocatori</h3>
      {#if players.length === 0}
        <p class="muted">Nessun giocatore nella campagna.</p>
      {:else}
        <ul class="presence-list">
          {#each players as player (player.id)}
            <li>
              <span>{player.name}</span>
              <span class="presence" class:online={onlineIds.has(player.id)}>
                {onlinePlayers === null ? 'In verifica' : onlineIds.has(player.id) ? 'Online' : 'Offline'}
              </span>
            </li>
          {/each}
        </ul>
      {/if}
    </section>
  {/if}

  {#if composerSession}
    {#key composerSession}
      <NotificationComposer
        {campaignId}
        {live}
        {players}
        sessionId={composerSession}
        ready={ready && currentSession === composerSession && isDungeonMaster === true}
        visible={visible && isDungeonMaster === true && (currentSession === composerSession || !ready)}
      />
    {/key}
  {/if}
</section>

<style>
  .live-workspace, .live-panel {
    display: grid;
    gap: .75rem;
  }

  .live-workspace[hidden] {
    display: none;
  }

  .live-status, h3, .muted {
    margin: 0;
  }

  .live-status {
    display: flex;
    align-items: center;
    gap: .5rem;
    color: var(--muted);
    font-size: .88rem;
  }

  .live-status::before {
    content: '';
    width: .5rem;
    height: .5rem;
    border-radius: 50%;
    background: currentColor;
  }

  .live-status.ready {
    color: #b4e2c5;
  }

  .muted {
    color: var(--muted);
  }

  .presence-list {
    display: grid;
    gap: .15rem;
    padding: 0;
    margin: 0;
    list-style: none;
  }

  li {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    gap: .8rem;
    padding: .6rem 0;
    overflow-wrap: anywhere;
  }

  li + li {
    border-top: 1px solid var(--border);
  }

  .presence {
    color: var(--muted);
    font-size: .85rem;
  }

  .presence.online {
    color: #b4e2c5;
  }
</style>
