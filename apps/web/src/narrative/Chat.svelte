<script lang="ts">
  import { getNarrativeDrafts } from './drafts';
  import { tick, untrack, onMount } from 'svelte';
  import { asBase64, mediaType } from '../assets/assets';
  import { campaignPath } from '../campaigns/api';
  import { readEntry } from '../catalog/api';
  import { newCommandId } from '../game/command';
  import { api } from '../ui/api';
  import { campaignOverlays } from '../ui/overlay-session';
  import Icon from '../ui/Icon.svelte';
  import ContentAttachments from './ContentAttachments.svelte';
  import DocumentReader from './DocumentReader.svelte';
  import { commandWriter, message, narrativePath, read } from './api';
  import { blankContent, contentPayload, type Content, type Publication, type Reference } from './model';
  import { day, hour, type ChatLine, type ChatPage, type Thread } from './chat-api';

  let {
    campaignId,
    isDm,
    accountId,
    epoch,
    revision,
    active = true,
    initialThreadId,
    onCompose,
  }: {
    campaignId: string;
    isDm: boolean;
    accountId: string;
    epoch: string;
    revision: number;
    active?: boolean;
    initialThreadId?: string;
    onCompose?: (id: string) => void;
  } = $props();
  onMount(() => campaignOverlays.register(() => dialog?.close()));
  let threads = $state<Thread[]>([]),
    selected = $state(''),
    outside = $state(true),
    canSend = $state(false);
  let rows = $state<ChatLine[]>([]),
    sessions = $state<ChatPage['sessions']>([]);
  let search = $state(''),
    session = $state(''),
    pinned = $state(false),
    older = $state(''),
    next = $state<string | null>(null);
  let quote = $state<ChatLine>(),
    editing = $state<ChatLine>(),
    detail = $state<ChatLine>(),
    refDetail = $state<Content>();
  let inspected = $state<Reference>();
  let error = $state(''),
    busy = $state(false),
    serial = $state(0),
    scrollbox = $state<HTMLElement>();
  let dialog = $state<HTMLDialogElement>(),
    draftText = $state(''),
    attached = $state(blankContent());
  let buffers = new Map<string, { text: string; attachments: Content; quote?: ChatLine; edit?: ChatLine }>();
  let scope = '',
    viewed = new Set<string>(),
    pendingReads = new Set<string>(),
    readTimer: ReturnType<typeof setTimeout>;
  const resumedText = getNarrativeDrafts().chatText;
  const write = commandWriter();
  let person = $derived(threads.find((t) => t.id === selected));
  let base = $derived('/chat/' + encodeURIComponent(selected));
  let threadKey = $derived(
    [campaignId, epoch, accountId, selected, person?.recipientJoinedAt ?? '', person?.characterId ?? ''].join('/'),
  );
  $effect(() => {
    const key = threadKey;
    if (scope !== key)
      untrack(() => {
        if (scope)
          buffers.set(scope, { text: draftText, attachments: $state.snapshot(attached), quote, edit: editing });
        const saved = buffers.get(key);
        draftText = saved?.text ?? resumedText.get(key) ?? '';
        attached = saved?.attachments ?? blankContent();
        quote = saved?.quote;
        editing = saved?.edit;
        scope = key;
        detail = undefined;
        refDetail = undefined;
        dialog?.close();
        older = '';
        search = '';
        session = '';
        pinned = false;
        rows = [];
        viewed = new Set();
        pendingReads.clear();
      });
  });
  $effect(() => {
    const key = threadKey,
      text = draftText;
    if (scope !== key || !person) return;
    if (text) resumedText.set(key, text);
    else resumedText.delete(key);
  });
  $effect(() => {
    const preferred = initialThreadId;
    if (preferred && isDm) selected = preferred;
  });
  $effect(() => {
    if (!active) return;
    const c = campaignId;
    void revision;
    void serial;
    const ctrl = new AbortController();
    read<{ items: Thread[]; canSend: boolean; betweenSessions: boolean }>(c, '/chat', ctrl.signal)
      .then((result) => {
        if (ctrl.signal.aborted) return;
        threads = result.items;
        canSend = result.canSend;
        outside = result.betweenSessions;
        if (!result.items.some((t) => t.id === selected)) selected = isDm ? (result.items[0]?.id ?? '') : accountId;
      })
      .catch((e) => {
        if (!ctrl.signal.aborted) {
          threads = [];
          rows = [];
          error = message(e);
        }
      });
    return () => ctrl.abort();
  });
  $effect(() => {
    if (!active || !selected || !person) return;
    const id = campaignId,
      path = base,
      cursor = older,
      q = search.trim(),
      filter = session,
      onlyPins = pinned;
    void revision;
    void serial;
    const ctrl = new AbortController(),
      params = new URLSearchParams({ limit: '30' });
    if (cursor) params.set('before', cursor);
    if (q) params.set('q', q);
    if (filter) params.set('sessionId', filter);
    if (onlyPins) params.set('pinned', 'true');
    const timer = setTimeout(
      async () => {
        try {
          const result = await read<ChatPage>(id, path + '?' + params, ctrl.signal);
          if (ctrl.signal.aborted) return;
          const stick =
            !cursor &&
            (!scrollbox ||
              !rows.length ||
              scrollbox.scrollHeight - scrollbox.scrollTop - scrollbox.clientHeight < 70);
          rows = result.items.reverse();
          next = result.nextCursor;
          sessions = result.sessions;
          error = '';
          if (detail) {
            try {
              const updated = await read<ChatLine>(id, path + '/messages/' + detail.id, ctrl.signal);
              if (!ctrl.signal.aborted) detail = updated;
            } catch {
              if (!ctrl.signal.aborted) {
                detail = undefined;
                dialog?.close();
              }
            }
          }
          await tick();
          if (stick && scrollbox && !ctrl.signal.aborted) scrollbox.scrollTop = scrollbox.scrollHeight;
        } catch (e) {
          if (!ctrl.signal.aborted) {
            rows = [];
            detail = undefined;
            refDetail = undefined;
            dialog?.close();
            error = message(e);
          }
        }
      },
      q ? 160 : 0,
    );
    return () => {
      clearTimeout(timer);
      ctrl.abort();
    };
  });
  function visibility(el: HTMLElement, line: ChatLine) {
    const observer = new IntersectionObserver(
      (entries) => {
        if (
          active &&
          el.checkVisibility() &&
          document.visibilityState === 'visible' &&
          entries[0].isIntersecting &&
          line.authorId !== accountId &&
          !viewed.has(line.id)
        ) {
          pendingReads.add(line.id);
          clearTimeout(readTimer);
          const id = campaignId,
            path = base,
            scopeAtRead = scope;
          readTimer = setTimeout(async () => {
            if (scope !== scopeAtRead || !active || document.visibilityState !== 'visible') return;
            const ids = [...pendingReads];
            pendingReads.clear();
            if (!ids.length) return;
            try {
              await api(narrativePath(id) + path + '/read', { method: 'PUT', body: { ids } });
              if (scope === scopeAtRead) ids.forEach((x) => viewed.add(x));
            } catch (e) {
              if (scope === scopeAtRead) error = message(e);
            }
          }, 100);
        }
      },
      { root: scrollbox, threshold: 0.1 },
    );
    observer.observe(el);
    return {
      destroy() {
        observer.disconnect();
      },
    };
  }
  async function send() {
    if (!selected || !canSend || busy) return;
    const key = threadKey,
      target = base;
    busy = true;
    error = '';
    try {
      if (editing)
        await write(campaignId, target + '/messages/' + editing.id, 'PUT', epoch, {
          expectedRevision: editing.revision,
          action: 'edit',
          body: draftText,
        });
      else {
        const content = contentPayload(attached);
        await write(campaignId, target, 'POST', epoch, {
          recipientJoinedAt: person?.recipientJoinedAt,
          characterId: person?.characterId ?? null,
          body: draftText,
          quoteId: quote?.id ?? null,
          assetIds: content.assetIds,
          references: content.references,
        });
      }
      buffers.delete(key);
      if (threadKey === key) {
        draftText = '';
        attached = blankContent();
        quote = undefined;
        editing = undefined;
        older = '';
        serial++;
      }
    } catch (e) {
      error = message(e);
    } finally {
      busy = false;
    }
  }
  async function upload(file: File) {
    return api<import('../assets/assets').Asset>(narrativePath(campaignId) + base + '/uploads', {
      method: 'POST',
      body: {
        name: file.name,
        mediaType: mediaType(file),
        content: await asBase64(file),
        characterId: person?.characterId ?? null,
        expectedMembershipEpoch: epoch,
        commandId: newCommandId(),
      },
    });
  }
  async function updateLine(line: ChatLine, action: string) {
    if (action === 'revoke' && !window.confirm('Revocare questo messaggio e i suoi allegati dalla conversazione?'))
      return;
    busy = true;
    try {
      await write(campaignId, base + '/messages/' + line.id, 'PUT', epoch, {
        action,
        expectedRevision: line.revision,
      });
      serial++;
    } catch (e) {
      error = message(e);
    } finally {
      busy = false;
    }
  }
  async function openQuote(id: string) {
    const key = threadKey;
    try {
      const item = await read<ChatLine>(campaignId, base + '/messages/' + id);
      if (key === threadKey && active) {
        detail = item;
        refDetail = undefined;
        dialog?.showModal();
      }
    } catch (e) {
      if (key === threadKey) error = message(e);
    }
  }
  function inspect(ref: Reference) {
    detail = undefined;
    inspected = ref;
    dialog?.showModal();
  }
  $effect(() => {
    const ref = inspected;
    void revision;
    if (!ref || !active) return;
    const ctrl = new AbortController();
    const job =
      ref.type === 'publication'
        ? read<Publication>(campaignId, '/inventory/' + ref.publicationId, ctrl.signal).then((p) => p.content)
        : readEntry(campaignId, ref, undefined, ctrl.signal).then((entry) => ({
            ...blankContent(),
            title: entry.name,
            markdown: entry.description,
          }));
    refDetail = undefined;
    job
      .then((content) => {
        if (!ctrl.signal.aborted) refDetail = content;
      })
      .catch((e) => {
        if (!ctrl.signal.aborted) {
          dialog?.close();
          error = message(e);
        }
      });
    return () => ctrl.abort();
  });
  async function changePolicy() {
    try {
      await api(narrativePath(campaignId) + '/chat-policy', {
        method: 'PUT',
        body: { expected: outside, betweenSessions: !outside },
      });
      serial++;
    } catch (e) {
      error = message(e);
    }
  }
</script>

<div class="chat-layout" class:with-threads={isDm}>
  {#if isDm}
    <aside class="chat-threads">
      <h2>Conversazioni</h2>
      {#each threads as t}<button
          type="button"
          class:selected={selected === t.id}
          aria-pressed={selected === t.id}
          onclick={() => (selected = t.id)}
        >
          <span>
            {t.name}{#if t.characterName}<small>{t.characterName}</small>{/if}
          </span>{#if t.unread}<b aria-label={t.unread + ' non letti'}>{t.unread}</b>{/if}
        </button>{/each}
      <details>
        <summary>Fuori sessione</summary><label>
          <input type="checkbox" checked={outside} onchange={changePolicy} /> Consenti comunicazioni narrative
        </label>
      </details>
    </aside>
  {/if}
  {#if person}
    <section class="conversation" aria-label="Conversazione privata">
      <header>
        <h2>{isDm ? person.name : 'Con i Dungeon Master'}</h2>
        {#if isDm && onCompose}<button class="n-link" type="button" onclick={() => onCompose?.(selected)}>
            Apri in Diretta <Icon name="chevron-right" />
          </button>{/if}
      </header>
      <details class="chat-filters">
        <summary>Cerca e filtra</summary>
        <div>
          <label>Cerca<input type="search" bind:value={search} oninput={() => (older = '')} /></label>
          <label>
            Sessione<select bind:value={session} onchange={() => (older = '')}>
              <option value="">Tutte</option>{#each sessions as s}<option value={s.id}>
                  {day(s.startedAt)} · {hour(s.startedAt)}
                </option>{/each}
            </select>
          </label>
          <label><input type="checkbox" bind:checked={pinned} onchange={() => (older = '')} /> Solo fissati</label>
        </div>
      </details>
      <div class="chronicle" bind:this={scrollbox} role="region" aria-label="Cronologia della conversazione">
        {#if next}<button class="n-link" onclick={() => (older = next ?? '')}>Messaggi precedenti</button>{/if}
        {#each rows as line, i (line.id)}
          {@const sameDay = i > 0 && day(rows[i - 1].createdAt) === day(line.createdAt)}
          {#if !sameDay}<div class="chat-day">{day(line.createdAt)}</div>{/if}
          <article use:visibility={line}>
            {#if !sameDay || rows[i - 1].authorId !== line.authorId}
              <header>
                <strong>{line.authorName}</strong>{#if line.authorRole === 'dm'}<small>Dungeon Master</small>{/if}
              </header>
            {/if}
            {#if line.quote}<button type="button" class="quotation" onclick={() => openQuote(line.quote!.id)}>
                {line.quote.authorName} · {line.quote.body || 'Allegato'}
              </button>{/if}
            {#if line.body}<p>{line.body}</p>{/if}
            {#each line.assets as asset}<a
                class="chat-link"
                target="_blank"
                rel="noreferrer"
                href={'/api/v1' + campaignPath(campaignId) + '/assets/' + asset.id + '/content'}
              >
                <Icon name="download" />{asset.name}
              </a>{/each}
            {#each line.references as ref}<button class="n-link" onclick={() => inspect(ref)}>
                <Icon name="book-open" />{ref.title}
              </button>{/each}
            <footer>
              <time datetime={line.createdAt}>{hour(line.createdAt)}</time>{#if line.editedAt}<small>
                  modificato
                </small>{/if}{#if line.pinned}<small>fissato</small>{/if}
              <details>
                <summary aria-label={'Opzioni del messaggio di ' + line.authorName}>Opzioni</summary>
                <div>
                  <button
                    onclick={() => {
                      quote = line;
                      editing = undefined;
                    }}
                  >
                    Cita
                  </button>
                  {#if line.authorId === accountId}<button
                      onclick={() => {
                        editing = line;
                        draftText = line.body;
                        quote = undefined;
                      }}
                    >
                      Modifica
                    </button>{/if}
                  {#if isDm}<button disabled={busy} onclick={() => updateLine(line, line.pinned ? 'unpin' : 'pin')}>
                      {line.pinned ? 'Rimuovi dai fissati' : 'Fissa'}
                    </button>{/if}
                  {#if isDm || line.authorId === accountId}<button
                      disabled={busy}
                      onclick={() => updateLine(line, 'revoke')}
                    >
                      Revoca
                    </button>{/if}
                </div>
              </details>
            </footer>
          </article>
        {:else}<p class="chat-empty">
            {search || session || pinned ? 'Nessun messaggio corrispondente.' : 'La conversazione è vuota.'}
          </p>{/each}
        {#if older}<button class="n-link" onclick={() => (older = '')}>Messaggi recenti</button>{/if}
      </div>
      <form
        class="chat-compose"
        onsubmit={(e) => {
          e.preventDefault();
          void send();
        }}
      >
        {#if quote || editing}<div class="quotation">
            {editing ? 'Modifica messaggio' : 'In risposta a ' + quote?.authorName}<button
              type="button"
              aria-label="Annulla"
              onclick={() => {
                quote = undefined;
                if (editing) draftText = '';
                editing = undefined;
              }}
            >
              <Icon name="x" />
            </button>
          </div>{/if}
        {#if !editing}<ContentAttachments
            {campaignId}
            {isDm}
            bind:content={attached}
            {revision}
            onUpload={upload}
            stagingPath={narrativePath(campaignId) + base + '/uploads'}
          />{/if}
        <div>
          <textarea
            rows="2"
            aria-label="Messaggio privato"
            placeholder="Scrivi un messaggio privato…"
            maxlength="8000"
            bind:value={draftText}
            disabled={!canSend}></textarea>
          <button
            type="submit"
            class="primary"
            disabled={!canSend ||
              busy ||
              (!draftText.trim() && !attached.assets.length && !attached.references.length)}
          >
            {editing ? 'Salva' : 'Invia'}
          </button>
        </div>
        {#if !canSend}<small>Le comunicazioni riprendono all’apertura della sessione.</small>{/if}
      </form>
    </section>
  {:else if isDm}<p>La conversazione sarà disponibile con un giocatore iscritto.</p>{/if}
</div>
{#if error}<p role="alert" class="campaign-problem">{error}</p>{/if}
<dialog
  bind:this={dialog}
  onclose={() => {
    inspected = undefined;
    detail = undefined;
    refDetail = undefined;
  }}
>
  <button type="button" class="n-link" onclick={() => dialog?.close()}><Icon name="x" />Chiudi</button>
  {#if detail}<h2>{detail.authorName}</h2>
    <p>{detail.body}</p>{/if}
  {#if refDetail}<DocumentReader {campaignId} content={refDetail} {revision} />{/if}
</dialog>

<style>
  .chat-layout,
  .conversation,
  .chat-threads {
    min-inline-size: 0;
  }
  .chat-layout {
    display: grid;
    gap: var(--space-5);
  }
  h2 {
    margin: 0;
    font: normal var(--section-size)/1.2 var(--heading);
  }
  .chat-threads {
    display: grid;
    align-content: start;
    gap: var(--space-2);
  }
  .chat-threads > button {
    display: flex;
    justify-content: space-between;
    text-align: start;
    padding: 0.55rem 0.7rem;
    border: 0;
    border-inline-start: 2px solid transparent;
    background: transparent;
    color: var(--ink);
  }
  .chat-threads > button.selected {
    border-inline-start-color: var(--accent);
    background: var(--surface);
  }
  .chat-threads small,
  .chat-threads details,
  .chat-empty,
  small,
  time,
  summary {
    color: var(--muted);
  }
  .chat-threads small {
    display: block;
  }
  summary {
    cursor: pointer;
    padding-block: 0.4rem;
    font-size: var(--label-size);
  }
  .conversation {
    display: grid;
    grid-template-rows: auto auto minmax(8rem, 1fr) auto;
    max-block-size: min(75dvh, 52rem);
  }
  .conversation > header,
  .chronicle article header,
  .chronicle article footer,
  .chat-compose > div,
  .chat-filters > div {
    display: flex;
    align-items: baseline;
    gap: var(--space-2);
    flex-wrap: wrap;
  }
  .conversation > header {
    justify-content: space-between;
  }
  .chat-filters label {
    min-width: 0;
  }
  .chronicle {
    overflow: auto;
    overscroll-behavior: contain;
    border-block: 1px solid var(--border);
    padding: 0.5rem 0.3rem;
    scrollbar-gutter: stable;
  }
  .chat-day {
    display: flex;
    align-items: center;
    gap: 0.8rem;
    margin-block: 1rem 0.7rem;
    color: var(--muted);
    font-size: var(--label-size);
  }
  .chat-day::after {
    content: '';
    flex: 1;
    border-block-start: 1px solid var(--border);
  }
  article {
    overflow-wrap: anywhere;
    padding-block: 0.2rem 0.55rem;
  }
  article p {
    margin: 0.12rem 0;
    white-space: pre-wrap;
    max-width: 76ch;
    color: var(--ink);
  }
  article strong {
    color: var(--accent);
  }
  article footer {
    font-size: 0.77rem;
    line-height: 1.4;
  }
  article footer summary {
    font-size: inherit;
    padding: 0;
  }
  article footer details[open] div {
    display: flex;
    gap: 0.4rem;
    flex-wrap: wrap;
  }
  .quotation {
    display: block;
    text-align: start;
    border: 0;
    border-inline-start: 2px solid var(--accent);
    background: transparent;
    color: var(--muted);
    padding: 0.3rem 0.6rem;
    margin-block: 0.3rem;
    overflow-wrap: anywhere;
  }
  .chat-link {
    display: inline-flex;
    align-items: center;
    gap: 0.4rem;
    margin-inline-end: 0.8rem;
  }
  .chat-compose {
    padding: 0.35rem 0 calc(0.2rem + env(safe-area-inset-bottom));
    background: var(--bg);
    max-height: 42dvh;
    overflow: auto;
  }
  .chat-compose > div {
    align-items: center;
    flex-wrap: nowrap;
  }
  .chat-compose textarea {
    min-width: 0;
    flex: 1 1 auto;
    resize: vertical;
    max-height: 18dvh;
  }
  dialog {
    max-width: min(42rem, 92vw);
    max-height: 85dvh;
    overflow: auto;
  }
  @media (min-width: 54rem) {
    .with-threads {
      grid-template-columns: minmax(11rem, 15rem) minmax(0, 1fr);
    }
    .chat-threads {
      border-inline-end: 1px solid var(--border);
      padding-inline-end: 1rem;
    }
  }
  @media (max-width: 53.99rem) {
    .chat-threads {
      display: flex;
      align-items: center;
      flex-wrap: wrap;
    }
    .chat-threads h2 {
      flex-basis: 100%;
    }
    .conversation {
      max-block-size: 70dvh;
    }
  }
</style>
