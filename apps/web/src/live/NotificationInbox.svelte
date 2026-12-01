<script lang="ts">
  import { tick } from 'svelte';
  import { api, errorMessage } from '../ui/api';
  import type { LiveClient, LiveState } from './client';

  let { state: liveState, live }: { state?: LiveState; live: LiveClient } = $props();
  let archiving = $state(new Set<string>());
  let error = $state('');
  let open = $state(false);
  let inbox = $state<HTMLDivElement>();
  let summary = $state<HTMLElement>();
  let announcement = $state('');
  let noticeScope = '';
  const seenNotices = new Set<string>();
  const previewId = $props.id();
  const summaryId = `${previewId}-summary`;
  const campaignId = $derived(liveState?.campaignId);
  const sessionId = $derived(liveState?.sessionId);
  const notices = $derived(liveState?.status === 'ready' ? liveState.notifications : []);
  const latest = $derived(notices.at(-1)); // Sync orders notices from oldest to newest.
  const newestFirst = $derived([...notices].reverse());
  const preview = $derived.by(() => {
    const characters = Array.from(latest?.message.trim().replace(/\s+/gu, ' ') ?? '');
    return characters.length > 120 ? `${characters.slice(0, 120).join('')}…` : characters.join('');
  });
  const dates = new Intl.DateTimeFormat('it-IT', { dateStyle: 'medium', timeStyle: 'short' });

  $effect(() => {
    if (campaignId && sessionId) error = '';
  });

  $effect(() => {
    if (!notices.length) open = false;
    if (liveState?.status !== 'ready' || !campaignId || !sessionId) {
      announcement = '';
      return;
    }

    const scope = `${campaignId}/${sessionId}`;
    if (noticeScope !== scope) {
      noticeScope = scope;
      seenNotices.clear();
    }
    const incoming = notices.filter(notice => !seenNotices.has(notice.id));
    for (const notice of incoming) seenNotices.add(notice.id);
    const newest = incoming.at(-1);
    if (!newest) {
      announcement = '';
      return;
    }
    announcement = incoming.length === 1
      ? `Nuova notifica da ${newest.senderName}. ${notices.length} in totale.`
      : `${incoming.length} nuove notifiche della sessione. ${notices.length} in totale.`;
  });

  $effect.pre(() => {
    const currentNotices = notices;
    if (liveState?.status !== 'ready') return;
    const focused = document.activeElement;
    if (!(focused instanceof HTMLButtonElement) || !inbox?.contains(focused)) return;
    const id = focused.dataset.noticeId;
    if (!id || currentNotices.some(notice => notice.id === id)) return;

    // A REST response or the realtime projection may remove the focused row.
    void tick().then(() => {
      if (!focused.isConnected && document.activeElement === document.body) {
        (summary ?? inbox)?.focus({ preventScroll: true });
      }
    });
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

<div class="notification-inbox" bind:this={inbox} tabindex="-1" data-pwa-update-blocked={archiving.size ? '' : undefined}>
  <p class="announcement" role="status">{announcement}</p>
  {#if latest}
    <aside aria-label="Notifiche della sessione">
      <details bind:open>
        <summary bind:this={summary} aria-labelledby={summaryId} aria-describedby={open ? undefined : previewId}>
          <span id={summaryId} class="summary-label">Notifiche della sessione <span class="summary-count">({notices.length})</span></span>
          {#if !open}
            <span id={previewId} class="latest">
              <strong>{latest.senderName}</strong>
              <span aria-hidden="true">·</span>
              <span class="latest-message">{preview}</span>
            </span>
          {/if}
          <span class="arrow" aria-hidden="true"></span>
        </summary>
        <ul>
          {#each newestFirst as notice (notice.id)}
            <li>
              <div class="byline">
                <strong>{notice.senderName}</strong>
                <span>Il Dungeon Master</span>
                <time datetime={notice.createdAt}>{dates.format(new Date(notice.createdAt))}</time>
              </div>
              <button type="button" data-notice-id={notice.id} aria-disabled={archiving.has(notice.id)} onclick={() => dismiss(notice.id)}>
                {archiving.has(notice.id) ? 'Archiviazione…' : 'Archivia notifica'}
              </button>
              <p class="notice-message">{notice.message}</p>
            </li>
          {/each}
        </ul>
        {#if error}<p role="alert">{error}</p>{/if}
      </details>
    </aside>
  {/if}
</div>

<style>
  .notification-inbox {
    min-width: 0;
    container-type: inline-size;
  }

  .announcement {
    position: absolute;
    width: 1px;
    height: 1px;
    margin: -1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  aside {
    margin-bottom: .85rem;
    border: 1px solid var(--border);
    border-inline-start: 2px solid var(--gold);
    border-radius: .5rem;
    background: var(--surface);
  }

  summary {
    display: grid;
    grid-template-columns: minmax(0, 1fr) max-content;
    align-items: center;
    gap: .15rem .65rem;
    min-height: 2.75rem;
    padding: .55rem .75rem;
    border-radius: .35rem;
    cursor: pointer;
  }

  summary::marker {
    content: '';
  }

  summary::-webkit-details-marker {
    display: none;
  }

  summary:hover {
    background: var(--raised);
  }

  .summary-label {
    color: var(--gold);
    font: 600 .9rem/1.25 var(--sans);
  }

  .summary-count {
    color: var(--muted);
    font-weight: 400;
  }

  .latest {
    grid-column: 1;
    display: flex;
    gap: .3rem;
    color: var(--muted);
    font-size: .82rem;
    line-height: 1.3;
    white-space: nowrap;
  }

  .latest strong, .latest-message {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .latest strong {
    max-width: 36%;
    color: var(--ink);
  }

  .arrow {
    grid-area: 1 / 2 / span 2;
    width: .42rem;
    height: .42rem;
    margin-inline: .15rem;
    border: solid var(--gold);
    border-width: 0 1px 1px 0;
    transform: translateY(-.1rem) rotate(45deg);
  }

  details[open] .arrow {
    transform: translateY(.1rem) rotate(225deg);
  }

  ul {
    max-height: min(17rem, 34dvh);
    overflow-y: auto;
    padding: 0 .5rem;
    margin: 0 .25rem .25rem;
    border-top: 1px solid var(--border);
    list-style: none;
  }

  li {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: start;
    gap: .35rem .75rem;
    padding: .6rem .25rem;
  }

  li + li {
    border-top: 1px solid var(--border);
  }

  .byline {
    display: flex;
    flex-wrap: wrap;
    gap: .15rem .6rem;
    align-items: baseline;
    min-width: 0;
    line-height: 1.35;
    overflow-wrap: anywhere;
  }

  .byline strong {
    min-width: 0;
    color: var(--ink);
    font-size: .93rem;
  }

  .byline :is(span, time) {
    color: var(--muted);
    font-size: .8rem;
  }

  p {
    margin: 0;
    overflow-wrap: anywhere;
  }

  .notice-message {
    grid-column: 1;
    max-width: 76ch;
    white-space: pre-wrap;
  }

  p[role='alert'] {
    margin: .5rem .75rem .65rem;
    color: #efb4ad;
  }

  button {
    grid-column: 2;
    grid-row: 1 / span 2;
    justify-self: start;
    min-height: 2.75rem;
    max-width: 100%;
    padding: .4rem .65rem;
    border: 1px solid transparent;
    border-radius: .35rem;
    background: transparent;
    color: var(--gold);
    font: 600 .86rem/1.25 var(--sans);
    overflow-wrap: anywhere;
  }

  button:hover:not([aria-disabled='true']) {
    background: var(--raised);
  }

  button[aria-disabled='true'] {
    color: var(--muted);
    cursor: wait;
  }

  :is(button, summary):focus-visible {
    outline: 2px solid var(--focus, var(--gold));
    outline-offset: -2px;
  }

  @container (max-width: 30rem) {
    li {
      grid-template-columns: minmax(0, 1fr);
    }

    button {
      grid-column: auto;
      grid-row: auto;
      margin-inline-start: -.45rem;
    }
  }
</style>
