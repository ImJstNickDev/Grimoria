<script lang="ts">
  import NarrativeMedia from '../assets/NarrativeMedia.svelte';
  import { getNarrativeDrafts } from './drafts';
  import { campaignDate, campaignPath } from '../campaigns/api';
  import { observeReading } from './reading';
  import { tick } from 'svelte';
  import Icon from '../ui/Icon.svelte';
  import DocumentReader from './DocumentReader.svelte';
  import ProgramReceipts from './ProgramReceipts.svelte';
  import { updateReceipt, message, read } from './api';
  import {
    contentKinds,
    type DocumentView,
    type Revision,
    type Publication,
    type Page,
    type Program,
  } from './model';
  let {
    campaignId,
    program,
    isDm,
    revision,
    onDraft,
    onExperience,
    onNewExperience,
    onUpdate,
  }: {
    campaignId: string;
    program: Program;
    isDm: boolean;
    revision: number;
    onDraft: (doc: DocumentView, duplicate: boolean, prior?: Revision) => void;
    onUpdate: () => void;
    onExperience: () => void;
    onNewExperience: () => void;
  } = $props();
  const drafts = getNarrativeDrafts(),
    saved = drafts.archive;
  let mediaOpen = $state(saved?.mediaOpen ?? false);
  let q = $state(saved?.q ?? ''),
    kind = $state(saved?.kind ?? ''),
    session = $state(saved?.session ?? ''),
    flag = $state(saved?.flag ?? ''),
    cursor = $state(saved?.cursor ?? ''),
    history = $state<string[]>(saved?.history ?? []);
  let docs = $state<DocumentView[]>([]),
    publications = $state<Publication[]>([]),
    next = $state<string | null>(null);
  let selected = $state(saved?.selected ?? ''),
    version = $state(''),
    delivery = $state(''),
    revisionPage = $state(''),
    pubCursor = $state('');
  let revisionHistory = $state<string[]>([]),
    pubHistory = $state<string[]>([]),
    issued = $state<Publication[]>([]),
    nextPub = $state<string | null>(null);
  let doc = $state<DocumentView>(),
    item = $state<Publication>(),
    sent = $state<Publication>();
  let error = $state(''),
    detailError = $state(''),
    busy = $state(false),
    loading = $state(false),
    sessions = $state<{ id: string; startedAt: string }[]>([]);
  let listPanel = $state<HTMLElement>(),
    detailPanel = $state<HTMLElement>();
  $effect(() => {
    drafts.archive = { q, kind, session, flag, cursor, history: $state.snapshot(history), selected, mediaOpen };
  });
  let collection = $derived(isDm ? '/library' : '/inventory');
  $effect(() => {
    const id = campaignId;
    void revision;
    if (isDm) return;
    const ctl = new AbortController();
    read<{ sessions: { id: string; startedAt: string }[] }>(id, '/inventory/sessions', ctl.signal)
      .then((result) => {
        if (!ctl.signal.aborted) sessions = result.sessions;
      })
      .catch(() => {
        if (!ctl.signal.aborted) sessions = [];
      });
    return () => ctl.abort();
  });
  $effect(() => {
    const params = new URLSearchParams({ limit: '20' }),
      id = campaignId,
      path = collection,
      dm = isDm;
    if (q.trim()) params.set('q', q.trim());
    if (kind) params.set('kind', kind);
    if (session) params.set('sessionId', session);
    if (flag) params.set(flag, 'true');
    if (cursor) params.set('before', cursor);
    void revision;
    const ctl = new AbortController();
    docs = [];
    publications = [];
    next = null;
    error = '';
    loading = true;
    const timer = setTimeout(async () => {
      try {
        if (dm) {
          const page = await read<Page<DocumentView>>(id, path + '?' + params, ctl.signal);
          if (!ctl.signal.aborted) {
            docs = page.items;
            next = page.nextCursor;
          }
        } else {
          const page = await read<Page<Publication>>(id, path + '?' + params, ctl.signal);
          if (!ctl.signal.aborted) {
            publications = page.items;
            next = page.nextCursor;
          }
        }
      } catch (e) {
        if (!ctl.signal.aborted) error = message(e);
      } finally {
        if (!ctl.signal.aborted) loading = false;
      }
    }, 100);
    return () => {
      clearTimeout(timer);
      ctl.abort();
    };
  });
  $effect(() => {
    void revision;
    const id = selected,
      dm = isDm,
      ctl = new AbortController();
    doc = undefined;
    item = undefined;
    detailError = '';
    if (!id) return;
    const path =
      collection +
      '/' +
      encodeURIComponent(id) +
      (dm && revisionPage ? '?before=' + encodeURIComponent(revisionPage) : '');
    const task = dm
      ? read<DocumentView>(campaignId, path, ctl.signal).then((v) => {
          if (!ctl.signal.aborted) doc = v;
        })
      : read<Publication>(campaignId, path, ctl.signal).then((v) => {
          if (!ctl.signal.aborted) item = v;
        });
    void task.catch((e) => {
      if (!ctl.signal.aborted) detailError = message(e);
    });
    return () => ctl.abort();
  });
  $effect(() => {
    const id = selected;
    void revision;
    if (!isDm || !id) return;
    const ctl = new AbortController(),
      params = new URLSearchParams({ documentId: id, limit: '20' });
    if (version) params.set('revisionId', version);
    if (pubCursor) params.set('before', pubCursor);
    issued = [];
    nextPub = null;
    read<Page<Publication>>(campaignId, '/publications?' + params, ctl.signal)
      .then((result) => {
        if (!ctl.signal.aborted) {
          issued = result.items;
          nextPub = result.nextCursor;
        }
      })
      .catch((e) => {
        if (!ctl.signal.aborted) detailError = message(e);
      });
    return () => ctl.abort();
  });
  $effect(() => {
    const id = delivery;
    void revision;
    sent = undefined;
    if (!id) return;
    const ctl = new AbortController();
    read<Publication>(campaignId, '/publications/' + id, ctl.signal)
      .then((v) => {
        if (!ctl.signal.aborted) sent = v;
      })
      .catch((e) => {
        if (!ctl.signal.aborted) detailError = message(e);
      });
    return () => ctl.abort();
  });
  $effect(() => {
    const node = detailPanel,
      p = item,
      id = campaignId;
    if (!node || !p?.receipt || p.receipt.readAt) return;
    return observeReading(
      node,
      () => updateReceipt(id, p.id, { state: 'read' }),
      (err) => (detailError = message(err)),
    );
  });
  const selectedVersion = $derived(doc?.revisions?.find((v) => v.id === version));
  function resetPage() {
    cursor = '';
    history = [];
  }
  async function open(id: string) {
    selected = id;
    version = '';
    delivery = '';
    revisionPage = '';
    pubCursor = '';
    revisionHistory = [];
    pubHistory = [];
    await tick();
    detailPanel?.focus();
  }
  async function back() {
    selected = '';
    await tick();
    listPanel?.focus();
  }
  async function pin(publication: Publication) {
    busy = true;
    try {
      await updateReceipt(campaignId, publication.id, { pinned: !publication.receipt?.pinned });
      onUpdate();
    } catch (e) {
      error = message(e);
    } finally {
      busy = false;
    }
  }
</script>

{#snippet thumbnail(content: DocumentView['content'])}
  {@const image = content.assets.find((asset) => asset.mediaType.startsWith('image/'))}
  {#if image}<img
      class="n-thumb"
      loading="lazy"
      src={'/api/v1' + campaignPath(campaignId) + '/assets/' + encodeURIComponent(image.id) + '/content'}
      alt=""
    />
  {:else}<Icon name={content.kind === 'experience' ? 'list' : 'book-open'} />{/if}
{/snippet}
{#if selected}
  <section class="n-stack" bind:this={detailPanel} tabindex="-1">
    <div class="n-actions">
      <button type="button" class="n-link" onclick={back}>
        <Icon name="arrow-left" />Torna {isDm ? 'alla libreria' : 'all’inventario'}
      </button>
      {#if doc}<button type="button" onclick={() => onDraft(doc!, false, selectedVersion)}>
          {selectedVersion ? 'Prepara questa revisione' : doc.content.kind === 'experience' ? 'Apri editor' : 'Apri bozza'}
        </button><button type="button" onclick={() => onDraft(doc!, true, selectedVersion)}>Duplica</button>{/if}
      {#if item}<button type="button" disabled={busy} onclick={() => pin(item!)}>
          {item.receipt?.pinned ? 'Rimuovi dai preferiti' : 'Aggiungi ai preferiti'}
        </button>{/if}
    </div>
    {#if doc?.revisions?.length}<label>
        Revisione<select
          bind:value={version}
          onchange={() => {
            delivery = '';
            pubCursor = '';
            pubHistory = [];
          }}
        >
          <option value="">Bozza corrente</option>{#each doc.revisions as rev}<option value={rev.id}>
              {campaignDate.format(new Date(rev.createdAt))}
            </option>{/each}
        </select>
      </label>{/if}
    {#if doc && (doc.nextRevisionCursor || revisionHistory.length)}<nav
        class="n-actions"
        aria-label="Pagine delle revisioni"
      >
        <button
          type="button"
          disabled={!revisionHistory.length}
          onclick={() => {
            revisionPage = revisionHistory.at(-1) ?? '';
            revisionHistory = revisionHistory.slice(0, -1);
            version = '';
          }}
        >
          Revisioni più recenti
        </button><button
          type="button"
          disabled={!doc.nextRevisionCursor}
          onclick={() => {
            revisionHistory = [...revisionHistory, revisionPage];
            revisionPage = doc!.nextRevisionCursor ?? '';
            version = '';
          }}
        >
          Revisioni precedenti
        </button>
      </nav>{/if}
    {#if doc || item}<DocumentReader
        {campaignId}
        content={selectedVersion?.content ?? doc?.content ?? item!.content}
        {revision}
      />
      {#if doc}
        {#if issued.length}<label>
            Pubblicazioni e ricevute<select bind:value={delivery}>
              <option value="">Scegli una pubblicazione</option>{#each issued as p}<option value={p.id}>
                  {campaignDate.format(new Date(p.createdAt))}
                </option>{/each}
            </select>
          </label>{/if}
        {#if nextPub || pubHistory.length}<nav class="n-actions" aria-label="Pagine delle pubblicazioni">
            <button
              type="button"
              disabled={!pubHistory.length}
              onclick={() => {
                pubCursor = pubHistory.at(-1) ?? '';
                pubHistory = pubHistory.slice(0, -1);
                delivery = '';
              }}
            >
              Pubblicazioni più recenti
            </button><button
              type="button"
              disabled={!nextPub}
              onclick={() => {
                pubHistory = [...pubHistory, pubCursor];
                pubCursor = nextPub ?? '';
                delivery = '';
              }}
            >
              Pubblicazioni precedenti
            </button>
          </nav>{/if}
        {#if sent}<ProgramReceipts
            {campaignId}
            epoch={program.membershipEpoch}
            programRevision={program.programRevision}
            publication={sent}
            administration
            {onUpdate}
          />{/if}
      {/if}
    {:else if !detailError}<p role="status">Apertura in corso…</p>{/if}
    {#if detailError}<p class="campaign-problem" role="alert">{detailError}</p>{/if}
  </section>
{:else}
  <section class="n-stack" bind:this={listPanel} tabindex="-1">
    <header class="n-heading"><h3>{isDm ? 'Libreria narrativa' : 'Inventario narrativo'}</h3>{#if isDm}<div class="n-actions">{#if drafts.experience?.title || drafts.experience?.graph.nodes.length}<button type="button" class="n-link" onclick={onExperience}>Riprendi editor</button>{/if}<button class="n-primary ne-library-create" type="button" onclick={onNewExperience}><Icon name="plus" size={17} />Nuova esperienza</button></div>{/if}</header>
    {#if isDm}<details class="n-tools" bind:open={mediaOpen}>
        <summary>Media della libreria</summary>
        {#if mediaOpen}<NarrativeMedia {campaignId} invalidation={revision} />{/if}
      </details>{/if}
    <div class="n-filters">
      <label>
        Cerca<input
          type="search"
          placeholder={isDm ? 'Cerca nelle bozze…' : 'Cerca nei contenuti ricevuti…'}
          bind:value={q}
          oninput={resetPage}
        />
      </label>
      <label>
        Tipo<select bind:value={kind} onchange={resetPage}>
          <option value="">Tutti i tipi</option>{#each Object.entries(contentKinds).filter(([key]) => isDm || key !== 'experience') as [key, label]}<option
              value={key}
            >
              {label}
            </option>{/each}
        </select>
      </label>
      {#if !isDm}
        <label>
          Sessione<select bind:value={session} onchange={resetPage}>
            <option value="">Tutte le sessioni</option>{#each sessions as s}<option value={s.id}>
                {campaignDate.format(new Date(s.startedAt))}
              </option>{/each}
          </select>
        </label>
        <label>
          Stato<select bind:value={flag} onchange={resetPage}>
            <option value="">Tutti</option><option value="unread">Da leggere</option><option value="pinned">
              Preferiti
            </option>
          </select>
        </label>
      {/if}
    </div>
    <ul class="n-index">
      {#each docs as d (d.id)}<li>
          <button type="button" onclick={() => open(d.id)}>
            {@render thumbnail(d.content)}<span>
              <strong>{d.content.title}</strong><small>
                {contentKinds[d.content.kind]} · {campaignDate.format(new Date(d.updatedAt))}
              </small>
            </span><Icon name="chevron-right" />
          </button>
        </li>{/each}
      {#each publications as p (p.id)}<li>
          <button type="button" onclick={() => open(p.id)}>
            {@render thumbnail(p.content)}<span>
              <strong>{p.content.title}</strong><small>
                {contentKinds[p.content.kind]} · {campaignDate.format(new Date(p.createdAt))}{!p.receipt?.readAt
                  ? ' · Da leggere'
                  : ''}{p.receipt?.pinned ? ' · Preferito' : ''}
              </small>
            </span><Icon name="chevron-right" />
          </button>
        </li>{/each}
    </ul>
    {#if error}<p class="campaign-problem" role="alert">{error}</p>{:else if loading}<p role="status">
        Caricamento…
      </p>{:else if !docs.length && !publications.length}<p class="n-empty">
        {q || kind || session || flag
          ? 'Nessun risultato.'
          : isDm
            ? 'Non ci sono ancora bozze salvate.'
            : 'Non hai ancora ricevuto contenuti narrativi.'}
      </p>{/if}
    {#if history.length || next}<nav class="n-actions" aria-label="Pagine">
        <button
          type="button"
          disabled={!history.length}
          onclick={() => {
            cursor = history.at(-1) ?? '';
            history = history.slice(0, -1);
          }}
        >
          Precedente
        </button><button
          type="button"
          disabled={!next}
          onclick={() => {
            history = [...history, cursor];
            cursor = next ?? '';
          }}
        >
          Successiva
        </button>
      </nav>{/if}
  </section>
{/if}
