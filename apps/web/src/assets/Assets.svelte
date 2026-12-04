<script lang="ts">
  import { onMount, tick, untrack } from 'svelte';
  import { ApiError, api, errorMessage } from '../ui/api';
  import AudienceFields from './AudienceFields.svelte';
  import {
    acceptedFiles, asBase64, durationLabel, maxBytes, mediaLimits, mediaType, sizeLabel, uploadVideo,
  } from './assets';
  import type { Asset, Audience, Character, MediaLimits } from './assets';

  type MutationTarget = 'upload' | 'audience' | 'delete';

  let { campaignId, canManage, invalidation = 0, paused = false, narrative = false }: {
    campaignId: string;
    canManage: boolean;
    invalidation?: number;
    paused?: boolean;
    narrative?: boolean;
  } = $props();

  let projection = $state<{
    campaign: string;
    manage: boolean;
    revision: number;
    assets: Asset[];
    characters: Character[];
    limits?: MediaLimits;
  }>();
  let loading = $state(true);
  let loadError = $state('');
  let message = $state('');
  let mutationError = $state('');
  let mutationTarget = $state<MutationTarget>();
  let writing = $state(false);
  let uploads = $state<FileList>();
  let uploadInput = $state<HTMLInputElement>();
  let section = $state<HTMLDivElement>();
  let pendingFocus: string | undefined;
  let uploadAudience = $state<Audience>('private');
  let uploadCharacter = $state('');
  let previewId = $state('');
  let query = $state('');
  let filter = $state('all');
  let sentBytes = $state<number>();
  let transferSize = $state(0);
  let uploadRequest: AbortController | undefined;
  let previewError = $state(false);
  let editingId = $state('');
  let audience = $state<Audience>('private');
  let characterId = $state('');
  let deletingId = $state('');
  let disposed = false;
  let request: AbortController | undefined;
  let draftCampaign: string | undefined;

  const context = $derived({ campaign: campaignId, manage: canManage, revision: invalidation, paused });
  const path = $derived(`/campaigns/${encodeURIComponent(campaignId)}/assets`);
  const current = $derived(
    !paused && projection?.campaign === campaignId && projection.manage === canManage && projection.revision === invalidation
      ? projection
      : undefined,
  );
  const characters = $derived(current?.characters ?? []);
  const assets = $derived((current?.assets ?? []).filter(asset =>
    (!narrative || asset.audience === 'private')
    && (!query || asset.name.toLocaleLowerCase('it').includes(query.trim().toLocaleLowerCase('it')))
    && (filter === 'all' || asset.mediaType.startsWith(filter)),
  ));
  const selectedVideo = $derived(uploads?.[0] && mediaType(uploads[0])?.startsWith('video/'));
  const previewAsset = $derived(current?.assets.find(asset => asset.id === previewId));

  function contentUrl(id: string) {
    return `/api/v1${path}/${encodeURIComponent(id)}/content`;
  }

  function clearDraft() {
    if (uploadInput) uploadInput.value = '';
    uploads = undefined;
    uploadAudience = 'private';
    uploadCharacter = '';
    editingId = '';
    deletingId = '';
    characterId = '';
    mutationError = '';
    message = '';
  }

  function rememberFocus() {
    const active = document.activeElement;
    if (active instanceof HTMLElement && section?.contains(active)) {
      pendingFocus = active.dataset.assetFocus;
    }
  }

  async function restoreFocus(controller: AbortController) {
    await tick();
    if (request !== controller || disposed || paused) return;
    const key = pendingFocus;
    pendingFocus = undefined;
    if (!key || !section?.getClientRects().length || document.activeElement !== document.body) return;
    const control = Array.from(section.querySelectorAll<HTMLElement>('[data-asset-focus]')).find(
      element => element.dataset.assetFocus === key && !element.matches(':disabled') && element.getClientRects().length,
    );
    (control ?? section).focus({ preventScroll: true });
  }

  // Capture before the invalidated projection is removed for access verification.
  $effect.pre(() => {
    void context;
    untrack(rememberFocus);
  });

  async function refresh() {
    rememberFocus();
    request?.abort();
    request = undefined;
    projection = undefined;
    loadError = '';
    previewError = false;
    const { paused: waiting, ...scope } = context;
    if (waiting) {
      loading = true;
      return;
    }
    if (document.visibilityState === 'hidden' || !navigator.onLine) {
      loading = false;
      loadError = 'Gli allegati sono disponibili con una connessione al server.';
      return;
    }
    const controller = new AbortController();
    request = controller;
    loading = true;
    try {
      const [assetList, characterList, limits] = await Promise.all([
        api<{ assets: Asset[] }>(path, { signal: controller.signal }),
        scope.manage && !narrative
          ? api<{ characters: Character[] }>(`/campaigns/${encodeURIComponent(scope.campaign)}/characters`, {
            signal: controller.signal,
          })
          : undefined,
        scope.manage ? mediaLimits(scope.campaign, controller.signal).catch(() => undefined) : undefined,
      ]);
      if (controller.signal.aborted || disposed) return;
      const activeCharacters = characterList?.characters.filter(character => character.status === 'active') ?? [];
      projection = { ...scope, assets: assetList.assets, characters: activeCharacters, limits };
      if (!assetList.assets.some(asset => asset.id === previewId)) previewId = '';
      if (!assetList.assets.some(asset => asset.id === editingId)) editingId = '';
      if (!assetList.assets.some(asset => asset.id === deletingId)) deletingId = '';
      if (!activeCharacters.some(character => character.id === uploadCharacter)) uploadCharacter = '';
      if (!activeCharacters.some(character => character.id === characterId)) characterId = '';
    } catch (error) {
      if (controller.signal.aborted || disposed) return;
      if (error instanceof ApiError && [401, 403, 404].includes(error.status)) clearDraft();
      loadError = errorMessage(error, 'Impossibile caricare gli allegati.');
    } finally {
      if (request === controller) {
        loading = false;
        void restoreFocus(controller);
      }
    }
  }

  $effect(() => {
    const { campaign, manage } = context;
    untrack(() => {
      if (draftCampaign !== campaign) pendingFocus = undefined;
      if (draftCampaign !== campaign || !manage) {
        uploadRequest?.abort();
        clearDraft();
      }
      draftCampaign = campaign;
      void refresh();
    });
  });

  onMount(() => {
    const refreshVisible = () => void refresh();
    const focusMoved = (event: FocusEvent) => {
      if (event.target !== document.body) pendingFocus = undefined;
    };
    document.addEventListener('focusin', focusMoved);
    const cleanup = () => {
      disposed = true;
      request?.abort();
      uploadRequest?.abort();
      document.removeEventListener('focusin', focusMoved);
      document.removeEventListener('visibilitychange', refreshVisible);
      window.removeEventListener('online', refreshVisible);
      window.removeEventListener('offline', refreshVisible);
      window.removeEventListener('pageshow', refreshVisible);
    };
    document.addEventListener('visibilitychange', refreshVisible);
    window.addEventListener('online', refreshVisible);
    window.addEventListener('offline', refreshVisible);
    window.addEventListener('pageshow', refreshVisible);
    return cleanup;
  });

  function audienceBody(value: Audience, target: string) {
    return { audience: value, ...(value === 'character' ? { characterId: target } : {}) };
  }

  async function mutate(target: MutationTarget, action: () => Promise<unknown>, success: string, fallback: string) {
    if (!current || !canManage || writing) return;
    const campaign = campaignId;
    const focused = document.activeElement;
    mutationTarget = target;
    writing = true;
    mutationError = '';
    message = '';
    try {
      await action();
      if (disposed || campaign !== campaignId || !canManage) return;
      editingId = '';
      deletingId = '';
      message = success;
      await refresh();
    } catch (error) {
      if (disposed || campaign !== campaignId || !canManage) return;
      mutationError = error instanceof DOMException && error.name === 'AbortError'
        ? 'Caricamento annullato.'
        : errorMessage(error, error instanceof ApiError ? error.detail ?? fallback : fallback);
    } finally {
      writing = false;
    }

    // Disabled controls can lose focus during a failed write.
    if (mutationError && focused instanceof HTMLElement && document.activeElement === document.body) {
      await tick();
      if (focused.isConnected && document.activeElement === document.body) {
        focused.focus({ preventScroll: true });
      }
    }
  }

  async function upload(event: SubmitEvent) {
    event.preventDefault();
    if (!current || !canManage || writing) return;
    mutationTarget = 'upload';
    message = '';
    mutationError = '';
    const file = uploads?.[0];
    const type = file && mediaType(file);
    const video = type?.startsWith('video/');
    if (!file || !type || file.size < 1 || (!video && file.size > maxBytes)) {
      mutationError = 'Scegli un file in un formato supportato. Il limite per immagini e documenti è 5 MiB.';
      return;
    }
    const limits = current.limits;
    if (video && (!limits || file.size > limits.maxVideoBytes || file.size > limits.availableBytes)) {
      mutationError = limits
        ? 'Il video supera la dimensione consentita o lo spazio disponibile.'
        : 'Il caricamento dei video non è disponibile.';
      return;
    }
    const url = path;
    const visibility = audienceBody(uploadAudience, uploadCharacter);
    await mutate('upload', async () => {
      if (video) {
        const controller = new AbortController();
        uploadRequest = controller;
        transferSize = file.size;
        sentBytes = 0;
        try {
          await uploadVideo(campaignId, file, controller.signal, sent => { sentBytes = sent; });
        } finally {
          uploadRequest = undefined;
          sentBytes = undefined;
        }
      } else {
        const content = await asBase64(file);
        if (disposed || url !== path || !canManage) return;
        await api<Asset>(url, {
          method: 'POST',
          body: { name: file.name, mediaType: type, content, ...visibility },
        });
      }
      if (disposed || url !== path || !canManage) return;
      if (uploadInput) uploadInput.value = '';
      uploads = undefined;
      uploadAudience = 'private';
      uploadCharacter = '';
    }, 'Allegato caricato.', 'Caricamento non riuscito. Verifica che il file rispetti il formato e le dimensioni indicati.');
  }

  function edit(asset: Asset) {
    editingId = asset.id;
    audience = asset.audience ?? 'private';
    characterId = asset.characterId ?? '';
    deletingId = '';
    mutationError = '';
    message = '';
  }

  function updateAudience(event: SubmitEvent, id: string) {
    event.preventDefault();
    const body = audienceBody(audience, characterId);
    return mutate(
      'audience',
      () => api<Asset>(`${path}/${encodeURIComponent(id)}/audience`, { method: 'PUT', body }),
      'Visibilità aggiornata.',
      'Modifica della visibilità non riuscita.',
    );
  }

  function remove(id: string) {
    return mutate(
      'delete',
      () => api<void>(`${path}/${encodeURIComponent(id)}`, { method: 'DELETE', body: {} }),
      'Allegato eliminato.',
      'Eliminazione dell’allegato non riuscita.',
    );
  }

  function togglePreview(id: string) {
    previewId = previewId === id ? '' : id;
    previewError = false;
  }

  function scopeLabel(asset: Asset) {
    switch (asset.audience) {
      case 'campaign': return 'Tutta la campagna';
      case 'character':
        return characters.find(character => character.id === asset.characterId)?.name
          ?? 'Personaggio inattivo o non disponibile';
      default: return 'Solo Dungeon Master';
    }
  }
</script>

<div
  class="asset-workspace"
  role="region"
  aria-label="Allegati"
  tabindex="-1"
  bind:this={section}
  aria-busy={loading}
  data-pwa-update-blocked={writing || (canManage && (uploads?.length || editingId || deletingId || uploadAudience !== 'private')) ? '' : undefined}
>
  {#if loading}
    <p role="status">Caricamento degli allegati…</p>
  {:else if loadError}
    <p role="alert">{loadError}</p>
    <button class="shell-button" type="button" data-asset-focus="retry" onclick={() => void refresh()}>Riprova</button>
  {:else if current}
    {#if canManage}
      <form class="upload" onsubmit={upload} aria-busy={writing && mutationTarget === 'upload'}>
        <div>
          <h3>Carica un allegato</h3>
          <p>PNG, JPEG, WebP, PDF o TXT · fino a 5 MiB. Immagini fino a 4096 × 4096 px.</p>
          {#if current.limits}
            <p>MP4 con H.264/AAC o WebM con VP8/VP9 e Opus/Vorbis · {sizeLabel(current.limits.maxVideoBytes)} per video, {sizeLabel(current.limits.availableBytes)} disponibili su {sizeLabel(current.limits.quotaBytes)}. Fino a {durationLabel(current.limits.maxDurationMs)} e {current.limits.concurrentUploads} caricamenti simultanei.</p>
          {/if}
        </div>
        <label class="shell-field">
          File
          <input type="file" data-asset-focus="upload-file" accept={acceptedFiles} bind:this={uploadInput} bind:files={uploads} disabled={writing} required={!uploads?.length} />
        </label>
        {#if !narrative && !selectedVideo}
          <AudienceFields bind:audience={uploadAudience} bind:characterId={uploadCharacter} focusPrefix="upload" {characters} disabled={writing} />
        {/if}
        {#if sentBytes !== undefined}
          <progress aria-label="Trasferimento video" value={sentBytes} max={transferSize || 1}></progress>
          <p role="status">{sentBytes >= transferSize ? 'Validazione del video in corso…' : 'Trasferimento del video in corso…'}</p>
        {/if}
        {#if mutationError && mutationTarget === 'upload'}
          <p class="error" role="alert">{mutationError}</p>
        {/if}
        <div class="actions">
          <button type="submit" class="shell-button shell-primary" data-asset-focus="upload-submit" disabled={writing}>Carica</button>
          {#if sentBytes !== undefined && sentBytes < transferSize}
            <button type="button" class="shell-button" onclick={() => uploadRequest?.abort()}>Annulla caricamento</button>
          {/if}
        </div>
      </form>
    {/if}

    {#if canManage && message}
      <p class="feedback" role="status">{message}</p>
    {/if}

    {#if narrative}
      <div class="asset-filters">
        <label class="shell-field">Cerca allegati <input type="search" bind:value={query} /></label>
        <label class="shell-field">Formato
          <select bind:value={filter}>
            <option value="all">Tutti</option>
            <option value="image/">Immagini</option>
            <option value="video/">Video</option>
            <option value="application/">PDF</option>
            <option value="text/">Testo</option>
          </select>
        </label>
      </div>
    {/if}
    {#if assets.length === 0}
      <p class="empty">Nessun allegato disponibile.</p>
    {:else}
      <ul class="asset-list" aria-label="Allegati disponibili">
        {#each assets as asset (asset.id)}
          <li>
            <div class="asset-row">
              <div class="asset-details">
                <strong>{asset.name}</strong>
                <span>{sizeLabel(asset.sizeBytes)}{asset.durationMs ? ` · ${durationLabel(asset.durationMs)} · ${asset.mediaType.slice(6).toUpperCase()}` : ''}{canManage && asset.audience ? ` · ${scopeLabel(asset)}` : ''}</span>
              </div>
              <div class="actions">
                {#if asset.mediaType.startsWith('image/') || asset.durationMs}
                  <button class="shell-button" type="button" data-asset-focus={asset.id + '-preview'} aria-expanded={previewAsset?.id === asset.id} aria-label={`${previewAsset?.id === asset.id ? 'Chiudi anteprima' : 'Anteprima'} di ${asset.name}`} onclick={() => togglePreview(asset.id)}>
                    {previewAsset?.id === asset.id ? 'Chiudi anteprima' : 'Anteprima'}
                  </button>
                {/if}
                <a class="shell-button shell-plain" data-asset-focus={asset.id + '-download'} href={contentUrl(asset.id)} download={asset.name} aria-label={`Scarica ${asset.name}`}>Scarica</a>
                {#if canManage}
                  {#if !narrative && !asset.durationMs}
                  <button class="shell-button" type="button" data-asset-focus={asset.id + '-edit'} disabled={writing} aria-label={`Modifica visibilità di ${asset.name}`} onclick={() => edit(asset)}>Visibilità</button>
                  {/if}
                  <button class="shell-button" type="button" data-asset-focus={asset.id + '-delete'} disabled={writing} aria-label={`Elimina ${asset.name}`} onclick={() => { deletingId = asset.id; editingId = ''; message = ''; mutationError = ''; }}>
                    Elimina
                  </button>
                {/if}
              </div>
            </div>

            {#if previewAsset?.id === asset.id}
              <div class="preview">
                {#if previewError}
                  <p role="alert">Anteprima non disponibile.</p>
                {:else if asset.durationMs}
                  <!-- svelte-ignore a11y_media_has_caption (The uploaded file supplies its own narrative content.) -->
                  <video src={contentUrl(asset.id)} controls playsinline preload="metadata" onerror={() => { previewError = true; }}></video>
                {:else}
                  <img src={contentUrl(asset.id)} alt={asset.name} onerror={() => { previewError = true; }} />
                {/if}
              </div>
            {/if}

            {#if canManage && editingId === asset.id}
              <form class="edit" onsubmit={(event) => updateAudience(event, asset.id)} aria-busy={writing && mutationTarget === 'audience'}>
                <AudienceFields bind:audience bind:characterId focusPrefix={asset.id} {characters} disabled={writing} />
                {#if mutationError && mutationTarget === 'audience'}<p class="error" role="alert">{mutationError}</p>{/if}
                <div class="actions">
                  <button type="submit" class="shell-button shell-primary" data-asset-focus={asset.id + '-save'} disabled={writing}>Salva visibilità</button>
                  <button class="shell-button" type="button" data-asset-focus={asset.id + '-cancel-edit'} disabled={writing} onclick={() => { editingId = ''; mutationError = ''; }}>Annulla</button>
                </div>
              </form>
            {:else if canManage && deletingId === asset.id}
              <div class="confirm" aria-busy={writing && mutationTarget === 'delete'}>
                <p>Eliminare «{asset.name}» per tutti?</p>
                {#if mutationError && mutationTarget === 'delete'}<p class="error" role="alert">{mutationError}</p>{/if}
                <div class="actions">
                  <button class="shell-button shell-danger" type="button" data-asset-focus={asset.id + '-confirm-delete'} disabled={writing} onclick={() => void remove(asset.id)}>Elimina allegato</button>
                  <button class="shell-button" type="button" data-asset-focus={asset.id + '-cancel-delete'} disabled={writing} onclick={() => { deletingId = ''; mutationError = ''; }}>Annulla</button>
                </div>
              </div>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
  {/if}
</div>

<style>
  .asset-workspace, .upload, .edit, .confirm {
    display: grid;
    gap: .75rem;
    min-width: 0;
  }

  .asset-workspace {
    container-type: inline-size;
    gap: var(--campaign-gap, 1.5rem);
  }

  .asset-workspace p {
    margin: 0;
    color: var(--muted);
    font-size: .88rem;
    overflow-wrap: anywhere;
  }

  .asset-workspace .error,
  .asset-workspace p[role='alert'] {
    color: var(--error);
  }

  .asset-workspace .feedback {
    color: var(--success);
  }

  .asset-workspace > button {
    justify-self: start;
  }

  .upload, .edit {
    width: min(100%, 42rem);
  }

  h3 {
    margin: 0 0 .25rem;
    color: var(--ink);
    font: var(--section-size)/var(--section-line-height) var(--heading);
  }

  input[type='file'] {
    padding: .2rem .35rem;
    text-overflow: ellipsis;
  }

  input[type='file']::file-selector-button {
    margin-inline-end: .5rem;
    min-height: var(--control-min);
    max-width: 100%;
    padding: .25rem .55rem;
    border: 1px solid transparent;
    border-radius: .25rem;
    background: var(--raised);
    color: var(--ink);
    font: 600 .85rem/1.25 var(--sans);
    cursor: pointer;
  }

  input[type='file']:disabled,
  input[type='file']:disabled::file-selector-button {
    cursor: not-allowed;
  }

  .asset-list {
    margin: 0;
    padding: 0;
    border-block-end: 1px solid var(--border);
    list-style: none;
  }

  .asset-list li {
    padding-block: var(--campaign-row-space, .85rem);
    border-block-start: 1px solid var(--border);
  }

  .asset-row {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: .25rem .9rem;
  }

  .asset-details {
    display: grid;
    min-width: 0;
    align-content: center;
    gap: .15rem;
    overflow-wrap: anywhere;
  }

  .asset-details strong {
    color: var(--ink);
    font-weight: 600;
  }

  .asset-details span {
    color: var(--muted);
    font-size: .82rem;
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0 .3rem;
  }

  .asset-row .actions {
    margin-inline-start: -.55rem;
  }

  .asset-row .shell-plain {
    text-decoration: none;
  }

  .asset-workspace:focus-visible {
    outline: 2px solid var(--focus);
    outline-offset: 3px;
  }

  .preview, .edit, .confirm {
    margin-top: .55rem;
    padding-block: .75rem .35rem;
    border-top: 1px solid var(--border);
  }

  .asset-filters {
    display: flex;
    flex-wrap: wrap;
    gap: .75rem;
  }

  .upload progress { width: min(100%, 22rem); }

  .preview img, .preview video {
    display: block;
    max-width: 100%;
    max-height: 65vh;
    object-fit: contain;
    border-radius: .35rem;
  }

  .empty {
    padding: .45rem 0;
  }

  @container (min-width: 39rem) {
    .asset-row {
      grid-template-columns: minmax(0, 1fr) max-content;
      align-items: center;
    }

    .asset-row .actions {
      justify-content: end;
      margin-inline-start: 0;
    }
  }
</style>
