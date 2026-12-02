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
  <p class="live-status" class:ready class:reconnecting={scope?.status === 'reconnecting'}
    class:revoked={scope?.status === 'revoked'} role="status">{statusLabel}</p>

  <div class="live-tools">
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

    {#if ready && currentSession && isDungeonMaster}
      <section class="presence-panel" aria-label="Presenza dei giocatori">
        <h3>Presenza dei giocatori</h3>
        {#if players.length === 0}
          <p class="muted">Nessun giocatore nella campagna.</p>
        {:else}
          <ul class="presence-list">
            {#each players as player (player.id)}
              <li>
                <span class="player-name">{player.name}</span>
                <span class="presence" class:online={onlineIds.has(player.id)}>
                  {onlinePlayers === null ? 'In verifica' : onlineIds.has(player.id) ? 'Online' : 'Offline'}
                </span>
              </li>
            {/each}
          </ul>
        {/if}
      </section>
    {/if}
  </div>
</section>

<style>
  .live-workspace {
    container-type: inline-size;
    min-width: 0;
  }

  .live-workspace[hidden] {
    display: none;
  }

  .live-status {
    display: flex;
    align-items: center;
    gap: .55rem;
    margin: 0;
    color: var(--muted);
    font-size: .86rem;
    line-height: 1.35;
  }

  .live-status::before {
    content: '';
    flex: 0 0 .42rem;
    height: .42rem;
    border-radius: 50%;
    background: currentColor;
  }

  .live-status.ready {
    color: var(--realtime);
  }

  .live-status.reconnecting {
    color: var(--warning);
  }

  .live-status.revoked {
    color: var(--error);
  }

  .live-tools {
    display: grid;
    gap: var(--campaign-gap, 1.5rem);
  }

  .live-tools:not(:empty) {
    margin-top: var(--campaign-row-space, .85rem);
  }

  .presence-panel {
    min-width: 0;
    padding-block-start: var(--campaign-row-space, .85rem);
    border-block-start: 1px solid var(--border);
  }

  h3 {
    margin: 0 0 .65rem;
    color: var(--ink);
    font: var(--section-size)/var(--section-line-height) var(--heading);
  }

  .muted {
    margin: 0;
    color: var(--muted);
    font-size: .88rem;
  }

  .presence-list {
    padding: 0;
    margin: 0;
    list-style: none;
  }

  li {
    display: grid;
    grid-template-columns: minmax(0, 1fr) max-content;
    align-items: baseline;
    gap: .65rem;
    padding-block: .55rem;
  }

  li + li {
    border-top: 1px solid var(--border);
  }

  .player-name {
    min-width: 0;
    overflow-wrap: anywhere;
  }

  .presence {
    color: var(--muted);
    font-size: .82rem;
  }

  .presence.online {
    color: var(--success);
  }

  @container (min-width: 42rem) {
    .live-tools:has(.presence-panel) {
      grid-template-columns: minmax(0, 1.45fr) minmax(0, 1fr);
      align-items: start;
    }
  }
</style>
