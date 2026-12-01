<script lang="ts">
  import { onDestroy, tick, untrack } from 'svelte';
  import { campaignPath } from '../../campaigns/api';
  import { latestRequest } from '../../campaigns/view';
  import { api, ApiError } from '../../ui/api';
  import { catalogError, readLock, searchCatalog } from '../api';
  import DraftEditor from './DraftEditor.svelte';
  import Publication from './Publication.svelte';
  import { defaultData, kindLabel } from './fields/schema';
  import { entryIdentifier, entryName, identifierPattern, sourcePattern } from './model';
  import type { CatalogReference, Draft, DuplicateOrigin, Entry, Release } from './model';
  import './homebrew.css';

  let { campaignId, onPublished, canPublishInstance = false, revision = 0, duplicateOrigin, onDuplicateHandled }: {
    campaignId: string;
    onPublished: () => void;
    canPublishInstance?: boolean;
    revision?: number;
    duplicateOrigin?: DuplicateOrigin;
    onDuplicateHandled?: () => void;
  } = $props();

  let manualOpened = $state(false);
  let page = $state<'drafts' | 'editor' | 'manual'>('drafts');
  let drafts = $state<Draft[]>();
  let releases = $state<Release[]>([]);
  let activeReleaseIds = $state<string[]>([]);
  let current = $state<Draft>();
  let entry = $state<Entry>();
  let baseline = $state('');
  let busy = $state(false);
  let manualBusy = $state(false);
  let unsavedConfirmation = $state(false);
  let loadProblem = $state('');
  let lockProblem = $state('');
  let problem = $state('');
  let saveProblem = $state('');
  let savedNotice = $state('');
  let notice = $state('');
  let heading = $state<HTMLHeadingElement>();
  let editorHeading = $state<HTMLHeadingElement>();
  let unsavedHeading = $state<HTMLHeadingElement>();
  let manualHeading = $state<HTMLHeadingElement>();
  let duplicateHeading = $state<HTMLHeadingElement>();
  let duplicateButton = $state<HTMLButtonElement>();
  let pendingDuplicate = $state<{name: string; kind: string; draft?: Draft; origin?: DuplicateOrigin}>();
  let duplicateSource = $state('');
  let duplicateId = $state('');
  let autoDuplicateId = $state(true);
  let referenceQuery = $state('');
  let catalogReferences = $state<CatalogReference[]>([]);
  let referenceResults = $state<number | null>(null);
  let loadingReferences = $state(false);
  let referenceProblem = $state('');
  const draftRequests = latestRequest();
  const lockRequests = latestRequest();
  const referenceRequests = latestRequest();
  let disposed = false;

  const path = $derived(`${campaignPath(campaignId)}/catalog`);
  const defaultSource = $derived(`homebrew-${campaignId}`);
  const dirty = $derived(page === 'editor' && !!entry && JSON.stringify(entry) !== baseline);
  const readonly = $derived(Boolean(current?.publishedReleaseId));
  const sources = $derived([...new Set([
    defaultSource,
    ...(drafts ?? []).map(({entry}) => entry.source).filter(Boolean),
    ...releases.flatMap((release) => release.sources.map((source) => source.id)),
  ])].sort());
  const references = $derived([...new Map([
    ...(drafts ?? []).filter((draft) => draft.entry.id && draft.entry.id !== entry?.id).map((draft) => ({
      id: draft.entry.id, name: entryName(draft.entry), kind: draft.entry.kind,
    })),
    ...catalogReferences.filter(({id}) => id !== entry?.id),
  ].map((reference) => [reference.id, reference])).values()]);

  onDestroy(() => {
    disposed = true;
    draftRequests.cancel();
    lockRequests.cancel();
    referenceRequests.cancel();
  });

  $effect(() => {
    const catalog = path;
    untrack(() => {
      page = 'drafts';
      manualOpened = false;
      current = undefined;
      entry = undefined;
      drafts = undefined;
      releases = [];
      activeReleaseIds = [];
      pendingDuplicate = undefined;
      catalogReferences = [];
      referenceResults = null;
      referenceQuery = '';
      referenceProblem = '';
      loadingReferences = false;
      referenceRequests.cancel();
      unsavedConfirmation = false;
      problem = '';
      notice = '';
      void loadDrafts(catalog);
    });
  });

  $effect(() => {
    void revision;
    void campaignId;
    untrack(() => void loadReleases());
  });

  $effect(() => {
    const origin = duplicateOrigin;
    if (origin) {
      untrack(() => {
        startDuplicate({name: origin.name, kind: origin.kind, origin});
        onDuplicateHandled?.();
      });
    }
  });

  function beforeUnload(event: BeforeUnloadEvent) {
    if (dirty || busy || manualBusy) event.preventDefault();
  }

  async function loadDrafts(catalog = path) {
    const request = draftRequests.begin();
    loadProblem = '';
    try {
      const result = await api<{drafts: Draft[]}>(`${catalog}/drafts`, {signal: request.signal});
      if (request.current()) drafts = result.drafts;
    } catch (error) {
      if (request.current()) loadProblem = catalogError(error, 'Impossibile caricare le bozze.');
    }
  }

  async function loadReleases(id = campaignId) {
    const request = lockRequests.begin();
    lockProblem = '';
    try {
      const result = await readLock(id, request.signal);
      if (request.current()) {
        releases = result.available;
        activeReleaseIds = result.releaseIds;
      }
    } catch (error) {
      if (request.current()) lockProblem = catalogError(error, 'Impossibile caricare i manuali disponibili.');
    }
  }

  async function findReferences() {
    const request = referenceRequests.begin();
    loadingReferences = true;
    referenceProblem = '';
    try {
      const result = await searchCatalog(campaignId, {q: referenceQuery, kind: '', source: '', offset: 0}, 'it', request.signal);
      if (request.current()) {
        catalogReferences = result.items;
        referenceResults = result.total;
      }
    } catch (error) {
      if (request.current()) referenceProblem = catalogError(error, 'Impossibile cercare nel catalogo.');
    } finally {
      if (request.current()) loadingReferences = false;
    }
  }

  async function setEditor(value: Entry, draft?: Draft) {
    saveProblem = '';
    savedNotice = '';
    current = draft;
    entry = copyEntry(value);
    baseline = JSON.stringify(entry);
    page = 'editor';
    await tick();
    editorHeading?.focus();
  }

  function copyEntry(value: Entry): Entry {
    const snapshot = structuredClone($state.snapshot(value));
    return {
      ...snapshot,
      translations: snapshot.translations ?? {},
      data: snapshot.data ?? {},
      relations: snapshot.relations ?? [],
    };
  }

  function newDraft() {
    problem = '';
    notice = '';
    void setEditor({
      id: '', kind: 'spell', source: defaultSource, revision: 1, visibility: 'dm',
      translations: {}, data: defaultData('spell'), relations: [],
    });
  }

  function upsertDraft(draft: Draft) {
    draftRequests.cancel();
    drafts = [draft, ...(drafts ?? []).filter(({id}) => id !== draft.id)];
  }

  async function openDraft(id: string) {
    if (busy) return;
    busy = true;
    problem = '';
    notice = '';
    try {
      const draft = await api<Draft>(`${path}/drafts/${encodeURIComponent(id)}`);
      if (disposed) return;
      upsertDraft(draft);
      await setEditor(draft.entry, draft);
    } catch (error) {
      problem = catalogError(error, 'Impossibile aprire la bozza.');
    } finally {
      busy = false;
    }
  }

  async function saveDraft(event: SubmitEvent) {
    event.preventDefault();
    if (busy || !entry || readonly) return;
    busy = true;
    unsavedConfirmation = false;
    problem = '';
    saveProblem = '';
    savedNotice = '';
    const draftId = current ? `/${encodeURIComponent(current.id)}` : '';
    try {
      const saved = await api<Draft>(`${path}/drafts${draftId}`, {
        method: current ? 'PUT' : 'POST',
        body: current ? {version: current.version, entry} : {entry},
      });
      if (disposed) return;
      upsertDraft(saved);
      current = saved;
      entry = copyEntry(saved.entry);
      baseline = JSON.stringify(entry);
      savedNotice = 'Bozza salvata.';
    } catch (error) {
      saveProblem = error instanceof ApiError && error.status === 409
        ? 'La bozza è cambiata in un’altra sessione. Le modifiche sono ancora qui. Copiale prima di riaprire la versione salvata.'
        : catalogError(error, 'Impossibile salvare la bozza.');
    } finally {
      busy = false;
    }
  }

  async function backToDrafts(discard = false) {
    if (dirty && !discard) {
      unsavedConfirmation = true;
      await tick();
      unsavedHeading?.focus();
      return;
    }
    current = undefined;
    entry = undefined;
    problem = '';
    notice = '';
    unsavedConfirmation = false;
    page = 'drafts';
    await tick();
    heading?.focus();
  }

  async function openManual() {
    problem = '';
    notice = '';
    page = 'manual';
    manualOpened = true;
    void loadDrafts();
    void loadReleases();
    await tick();
    manualHeading?.focus();
  }

  async function startDuplicate(value: NonNullable<typeof pendingDuplicate>) {
    if (page === 'manual') page = 'drafts';
    pendingDuplicate = value;
    duplicateSource = defaultSource;
    autoDuplicateId = true;
    updateDuplicateId();
    await tick();
    duplicateHeading?.focus();
  }

  async function cancelDuplicate() {
    pendingDuplicate = undefined;
    problem = '';
    await tick();
    (page === 'editor' ? duplicateButton : heading)?.focus();
  }

  function updateDuplicateId() {
    if (pendingDuplicate && autoDuplicateId) {
      duplicateId = entryIdentifier(pendingDuplicate.kind, duplicateSource, `${pendingDuplicate.name} variante`);
    }
  }

  async function duplicate(event: SubmitEvent) {
    event.preventDefault();
    if (busy || !pendingDuplicate) return;
    if (dirty) {
      problem = 'Salva la bozza aperta prima di modificarne un’altra.';
      return;
    }
    busy = true;
    problem = '';
    notice = '';
    const {draft, origin} = pendingDuplicate;
    try {
      const base = {entryId: duplicateId, source: duplicateSource};
      const route = draft ? `/drafts/${encodeURIComponent(draft.id)}/duplicate` : '/drafts/duplicate';
      const body = draft ? {...base, version: draft.version} : {...base, releaseId: origin?.releaseId, originEntryId: origin?.entryId};
      const copy = await api<Draft>(`${path}${route}`, {method: 'POST', body});
      if (disposed) return;
      upsertDraft(copy);
      pendingDuplicate = undefined;
      await setEditor(copy.entry, copy);
      notice = 'Variante salvata come nuova bozza.';
    } catch (error) {
      problem = catalogError(error, 'Impossibile duplicare la voce.');
    } finally {
      busy = false;
    }
  }

  function onManualPublished() {
    void loadDrafts();
    void loadReleases();
    onPublished();
  }
</script>

<svelte:window onbeforeunload={beforeUnload} />

<div class="brew-flow homebrew" data-pwa-update-blocked={busy || manualBusy || dirty || pendingDuplicate ? '' : undefined}>
  {#if page === 'drafts'}
    <header class="brew-header">
      <h3 tabindex="-1" bind:this={heading}>Bozze homebrew</h3>
      <div class="shell-actions">
        <button type="button" class="shell-button shell-primary" onclick={newDraft} disabled={busy || !!pendingDuplicate || !drafts}>Nuova bozza</button>
        <button type="button" class="shell-button" onclick={openManual} disabled={busy || !!pendingDuplicate || !drafts?.some((draft) => !draft.publishedReleaseId)}>Prepara manuale</button>
      </div>
    </header>
    {#if drafts?.length}
      <ul class="brew-draft-list">
        {#each drafts as draft (draft.id)}
          <li>
            <button type="button" class="shell-button brew-draft" onclick={() => openDraft(draft.id)} disabled={busy || !!pendingDuplicate}>
              <span>
                <strong>{entryName(draft.entry)}</strong>
                <small>{kindLabel(draft.entry.kind)} · {draft.publishedReleaseId ? 'Pubblicata' : 'Bozza'}</small>
                {#if draft.provenance}<small>Variante · {draft.entry.id}</small>{/if}
              </span>
              <span class="brew-arrow" aria-hidden="true">→</span>
            </button>
          </li>
        {/each}
      </ul>
    {:else if drafts}
      <p class="shell-hint">Nessuna bozza in questa campagna.</p>
    {:else if !loadProblem}
      <p class="shell-hint" role="status">Caricamento delle bozze…</p>
    {/if}
  {:else}
    <div><button type="button" class="shell-button shell-plain" onclick={() => backToDrafts()} disabled={busy || manualBusy}>← Torna alle bozze</button></div>
  {/if}

  {#if loadProblem}
    <div class="brew-result">
      <p class="shell-alert" role="alert">{loadProblem}</p>
      <div><button type="button" class="shell-button shell-plain" onclick={() => loadDrafts()}>Ricarica bozze</button></div>
    </div>
  {/if}

  {#if problem}<p class="shell-alert" role="alert">{problem}</p>{/if}
  {#if notice}<p class="brew-notice" role="status">{notice}</p>{/if}

  {#if pendingDuplicate}
    <form class="brew-section brew-duplicate" onsubmit={duplicate}>
      <h3 tabindex="-1" bind:this={duplicateHeading}>Duplica {pendingDuplicate.name}</h3>
      <fieldset class="brew-reset brew-flow" disabled={busy}>
        <div class="brew-grid">
          <label class="shell-field">
            Fonte della variante
            <input required maxlength="256" pattern={sourcePattern} value={duplicateSource} oninput={(event) => {
              duplicateSource = event.currentTarget.value;
              updateDuplicateId();
            }} />
          </label>
          <label class="shell-field">
            Identificativo della variante
            <input required maxlength="256" pattern={identifierPattern} value={duplicateId} oninput={(event) => {
              autoDuplicateId = false;
              duplicateId = event.currentTarget.value;
            }} />
          </label>
        </div>
        <div class="shell-actions">
          <button type="submit" class="shell-button shell-primary">Salva variante</button>
          <button type="button" class="shell-button" onclick={cancelDuplicate}>Annulla duplicazione</button>
        </div>
      </fieldset>
    </form>
  {/if}

  {#if page === 'editor' && entry}
    <header class="brew-header">
      <div>
        <h3 tabindex="-1" bind:this={editorHeading}>{current ? entryName(current.entry) : 'Nuova bozza'}</h3>
        {#if readonly}<p class="shell-hint">Pubblicata · revisione {entry.revision}</p>{/if}
      </div>
      {#if current && !pendingDuplicate}
        <button type="button" class="shell-button shell-plain" disabled={busy || dirty} bind:this={duplicateButton} onclick={() => {
          if (current) void startDuplicate({name: entryName(current.entry), kind: current.entry.kind, draft: current});
        }}>Duplica bozza</button>
      {/if}
    </header>

    {#if unsavedConfirmation}
      <div class="brew-result">
        <h4 tabindex="-1" bind:this={unsavedHeading}>Modifiche da salvare</h4>
        <p>Uscendo dalla bozza perderai le modifiche locali.</p>
        <div class="shell-actions">
          <button type="button" class="shell-button" onclick={() => {
            unsavedConfirmation = false;
            editorHeading?.focus();
          }}>Resta nella bozza</button>
          <button type="button" class="shell-button" onclick={() => backToDrafts(true)}>Esci senza salvare</button>
        </div>
      </div>
    {/if}

    {#if current?.provenance}
      <p class="shell-hint">Origine <code>{current.provenance.entryId}</code> · revisione {current.provenance.revision}</p>
    {/if}

    {#snippet referenceLookup()}
      <details class="brew-look-up">
        <summary>Cerca riferimenti nel catalogo</summary>
        <div class="brew-flow" role="search" aria-label="Riferimenti di catalogo">
          <div class="brew-search">
            <label class="shell-field">
              Nome o identificativo
              <input type="search" bind:value={referenceQuery} onkeydown={(event) => {
                if (event.key === 'Enter' && !event.isComposing) {
                  event.preventDefault();
                  void findReferences();
                }
              }} />
            </label>
            <button class="shell-button" type="button" onclick={findReferences}>{loadingReferences ? 'Ricerca…' : 'Cerca riferimenti'}</button>
          </div>
          {#if referenceProblem}<p class="shell-alert" role="alert">{referenceProblem}</p>{/if}
          {#if referenceResults !== null}
            <p class="shell-hint" role="status">
              {#if referenceResults > catalogReferences.length}
                {catalogReferences.length} di {referenceResults} risultati. Restringi la ricerca per trovarne altri.
              {:else}
                {referenceResults} risultati.
              {/if}
            </p>
            {#if catalogReferences.length}
              <ul class="brew-reference-list">
                {#each catalogReferences as reference, index (`${reference.id}-${index}`)}
                  <li>{reference.name} <code>{reference.id}</code></li>
                {/each}
              </ul>
            {/if}
          {/if}
        </div>
      </details>
    {/snippet}

    <form class="brew-flow" novalidate onsubmit={saveDraft}>
      <fieldset class="brew-reset brew-flow" disabled={busy}>
        <DraftEditor bind:entry newDraft={!current} {readonly} {references} {sources} {referenceLookup} />
        {#if !readonly}
          <div class="brew-save shell-actions">
            <button type="submit" class="shell-button shell-primary" disabled={busy || (!dirty && Boolean(current))}>
              {busy ? 'Salvataggio…' : 'Salva bozza'}
            </button>
            {#if dirty}
              <span class="shell-hint">Modifiche da salvare</span>
            {:else if savedNotice}
              <span class="brew-save-status" role="status">{savedNotice}</span>
            {/if}
          </div>
          {#if saveProblem}<p class="shell-alert" role="alert">{saveProblem}</p>{/if}
        {/if}
      </fieldset>
    </form>
  {/if}

  {#if manualOpened}
    <div class="brew-flow" hidden={page !== 'manual'}>
      <header class="brew-header">
        <h3 tabindex="-1" bind:this={manualHeading}>Prepara un manuale</h3>
      </header>
      {#if lockProblem}
        <div class="brew-result">
          <p class="shell-alert" role="alert">{lockProblem}</p>
          <div><button type="button" class="shell-button shell-plain" onclick={() => loadReleases()}>Ricarica manuali</button></div>
        </div>
      {/if}
      <Publication {path} drafts={drafts ?? []} {releases} {activeReleaseIds} {canPublishInstance} onPublished={onManualPublished} onBusy={(value) => manualBusy = value} />
    </div>
  {/if}
</div>
