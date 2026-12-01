<script lang="ts">
  import { api, errorMessage } from '../ui/api';
  import type { LiveClient, LiveState } from './client';

  let { state: liveState, live }: { state?: LiveState; live: LiveClient } = $props();
  let archiving = $state(new Set<string>());
  let error = $state('');
  const campaignId = $derived(liveState?.campaignId);
  const sessionId = $derived(liveState?.sessionId);
  const notices = $derived(liveState?.status === 'ready' ? liveState.notifications : []);
  const dates = new Intl.DateTimeFormat('it-IT', { dateStyle: 'medium', timeStyle: 'short' });

  $effect(() => {
    if (campaignId && sessionId) error = '';
  });

  async function dismiss(id: string) {
    const campaign = campaignId;
    const session = sessionId;
    if (!campaign || !session || archiving.has(id)) return;
    archiving = new Set(archiving).add(id);
    error = '';

    try {
      await api(`/campaigns/${campaign}/sessions/${session}/notifications/${id}/dismiss`, {
        method: 'POST',
        body: {},
      });
      live.markDismissed(campaign, session, id);
    } catch (cause) {
      if (campaignId === campaign && sessionId === session) {
        error = errorMessage(cause, 'Impossibile archiviare la notifica.');
      }
    } finally {
      archiving = new Set([...archiving].filter(value => value !== id));
    }
  }
</script>

<div class="notification-inbox" aria-live="polite" data-pwa-update-blocked={archiving.size ? '' : undefined}>
  {#if notices.length}
    <aside aria-label="Notifiche della sessione">
      <h2>Notifiche della sessione</h2>
      <ul>
        {#each notices as notice (notice.id)}
          <li>
            <div class="notice">
              <p class="byline"><strong>{notice.senderName}</strong> <span>Il Dungeon Master</span></p>
              <p>{notice.message}</p>
              <time datetime={notice.createdAt}>{dates.format(new Date(notice.createdAt))}</time>
            </div>
            <button type="button" disabled={archiving.has(notice.id)} onclick={() => dismiss(notice.id)}>
              {archiving.has(notice.id) ? 'Archiviazione…' : 'Archivia notifica'}
            </button>
          </li>
        {/each}
      </ul>
      {#if error}<p role="alert">{error}</p>{/if}
    </aside>
  {/if}
</div>

<style>
  .notification-inbox {
    min-width: 0;
  }

  aside {
    width: min(100%, 38rem);
    margin-bottom: 1.15rem;
    padding: .8rem;
    border: 1px solid var(--border);
    border-radius: .65rem;
    background: var(--surface);
  }

  h2 {
    margin: 0 0 .45rem;
    color: var(--gold);
    font-size: .93rem;
  }

  ul {
    max-height: 40dvh;
    overflow-y: auto;
    padding: 0;
    margin: 0;
    list-style: none;
  }

  li {
    display: flex;
    align-items: flex-start;
    flex-wrap: wrap;
    gap: .55rem;
    padding: .5rem 0;
  }

  li + li {
    border-top: 1px solid var(--border);
  }

  .notice {
    flex: 1 1 13rem;
    min-width: 0;
  }

  p {
    margin: 0;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .byline {
    display: flex;
    flex-wrap: wrap;
    gap: .25rem .55rem;
    align-items: baseline;
    margin-bottom: .2rem;
  }

  .byline span {
    color: var(--muted);
    font-size: .78rem;
  }

  time {
    color: var(--muted);
    font-size: .78rem;
  }

  button {
    min-height: 2.75rem;
    padding: .45rem .65rem;
    border: 1px solid var(--border);
    border-radius: .45rem;
    background: #191621;
    color: inherit;
    font-size: .88rem;
  }
</style>
