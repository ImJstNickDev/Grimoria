<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { ApiError, api, errorMessage } from '../ui/api';
  import AudienceFields from './AudienceFields.svelte';
  import { acceptedFiles, asBase64, maxBytes, mediaType, sizeLabel } from './assets';
  import type { Asset, Audience, Character } from './assets';

  let { campaignId, canManage, invalidation = 0, paused = false }: {
    campaignId: string;
    canManage: boolean;
    invalidation?: number;
    paused?: boolean;
  } = $props();

  let projection = $state<{
    campaign: string;
    manage: boolean;
    revision: number;
    assets: Asset[];
    characters: Character[];
  }>();
  let loading = $state(true);
  let loadError = $state('');
  let message = $state('');
  let mutationError = $state('');
  let writing = $state(false);
  let uploads = $state<FileList>();
  let uploadInput = $state<HTMLInputElement>();
  let uploadAudience = $state<Audience>('private');
  let uploadCharacter = $state('');
  let previewId = $state('');
  let previewError = $state(false);
  let editingId = $state('');
  let audience = $state<Audience>('private');
  let characterId = $state('');
  let deletingId = $state('');
  let disposed = false;
  let request: AbortController | undefined;
  let draftCampaign: string | undefined;

  const path = $derived(`/campaigns/${encodeURIComponent(campaignId)}/assets`);
  const current = $derived(
    !paused && projection?.campaign === campaignId && projection.manage === canManage && projection.revision === invalidation
      ? projection
      : undefined,
  );
  const characters = $derived(current?.characters ?? []);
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

  async function refresh() {
    request?.abort();
    request = undefined;
    projection = undefined;
    loadError = '';
    previewError = false;
    if (paused) {
      loading = true;
      return;
    }
    if (document.visibilityState === 'hidden' || !navigator.onLine) {
      loading = false;
      loadError = 'Gli allegati sono disponibili con una connessione al server.';
      return;
    }
    const controller = new AbortController();
    const scope = { campaign: campaignId, manage: canManage, revision: invalidation };
    request = controller;
    loading = true;
    try {
      const [assetList, characterList] = await Promise.all([
        api<{ assets: Asset[] }>(path, { signal: controller.signal }),
        scope.manage
          ? api<{ characters: Character[] }>(`/campaigns/${encodeURIComponent(scope.campaign)}/characters`, {
            signal: controller.signal,
          })
          : undefined,
      ]);
      if (controller.signal.aborted || disposed) return;
      const activeCharacters = characterList?.characters.filter(character => character.status === 'active') ?? [];
      projection = { ...scope, assets: assetList.assets, characters: activeCharacters };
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
      if (request === controller) loading = false;
    }
  }

  $effect(() => {
    const campaign = campaignId;
    const manage = canManage;
    const revision = invalidation;
    const waiting = paused;
    untrack(() => {
      if (draftCampaign !== campaign || !manage) clearDraft();
      draftCampaign = campaign;
      void refresh();
    });
  });

  onMount(() => {
    const refreshVisible = () => void refresh();
    const cleanup = () => {
      disposed = true;
      request?.abort();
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

  async function mutate(action: () => Promise<unknown>, success: string, fallback: string) {
    if (!current || !canManage || writing) return;
    const campaign = campaignId;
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
      mutationError = errorMessage(error, fallback);
    } finally {
      writing = false;
    }
  }

  async function upload(event: SubmitEvent) {
    event.preventDefault();
    message = '';
    mutationError = '';
    const file = uploads?.[0];
    const type = file && mediaType(file);
    if (!file || !type || file.size < 1 || file.size > maxBytes) {
      mutationError = 'Scegli un file in un formato supportato, fino a 5 MiB.';
      return;
    }
    const url = path;
    const visibility = audienceBody(uploadAudience, uploadCharacter);
    await mutate(async () => {
      const content = await asBase64(file);
      if (disposed || url !== path || !canManage) return;
      await api<Asset>(url, {
        method: 'POST',
        body: { name: file.name, mediaType: type, content, ...visibility },
      });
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
      () => api<Asset>(`${path}/${encodeURIComponent(id)}/audience`, { method: 'PUT', body }),
      'Visibilità aggiornata.',
      'Modifica della visibilità non riuscita.',
    );
  }

  function remove(id: string) {
    return mutate(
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
  aria-busy={loading}
  data-pwa-update-blocked={writing || (canManage && (uploads?.length || editingId || deletingId || uploadAudience !== 'private')) ? '' : undefined}
>
  {#if loading}
    <p role="status">Caricamento degli allegati…</p>
  {:else if loadError}
    <p role="alert">{loadError}</p>
    <button type="button" onclick={() => void refresh()}>Riprova</button>
  {:else if current}
    {#if canManage}
      <form class="upload" onsubmit={upload}>
        <div>
          <h3>Carica un allegato</h3>
          <p>PNG, JPEG, WebP, PDF o TXT · fino a 5 MiB. Immagini fino a 4096 × 4096 px.</p>
        </div>
        <label class="file">
          File
          <input type="file" accept={acceptedFiles} bind:this={uploadInput} bind:files={uploads} disabled={writing} required={!uploads?.length} />
        </label>
        <div class="fields">
          <AudienceFields bind:audience={uploadAudience} bind:characterId={uploadCharacter} {characters} disabled={writing} />
          <button type="submit" class="primary" disabled={writing}>Carica</button>
        </div>
      </form>
    {/if}

    {#if current.assets.length === 0}
      <p class="empty">Nessun allegato disponibile.</p>
    {:else}
      <ul class="asset-list" aria-label="Allegati disponibili">
        {#each current.assets as asset (asset.id)}
          <li>
            <div class="asset-row">
              <div class="asset-details">
                <strong>{asset.name}</strong>
                <span>{sizeLabel(asset.sizeBytes)}{canManage && asset.audience ? ` · ${scopeLabel(asset)}` : ''}</span>
              </div>
              <div class="actions">
                {#if asset.mediaType.startsWith('image/')}
                  <button type="button" aria-expanded={previewAsset?.id === asset.id} aria-label={`Anteprima di ${asset.name}`} onclick={() => togglePreview(asset.id)}>
                    {previewAsset?.id === asset.id ? 'Chiudi anteprima' : 'Anteprima'}
                  </button>
                {/if}
                <a class="button" href={contentUrl(asset.id)} download={asset.name} aria-label={`Scarica ${asset.name}`}>Scarica</a>
                {#if canManage}
                  <button type="button" disabled={writing} aria-label={`Modifica visibilità di ${asset.name}`} onclick={() => edit(asset)}>Visibilità</button>
                  <button type="button" disabled={writing} aria-label={`Elimina ${asset.name}`} onclick={() => { deletingId = asset.id; editingId = ''; message = ''; mutationError = ''; }}>
                    Elimina
                  </button>
                {/if}
              </div>
            </div>

            {#if previewAsset?.id === asset.id}
              <div class="preview">
                {#if previewError}
                  <p role="alert">Anteprima non disponibile.</p>
                {:else}
                  <img src={contentUrl(asset.id)} alt={asset.name} onerror={() => { previewError = true; }} />
                {/if}
              </div>
            {/if}

            {#if canManage && editingId === asset.id}
              <form class="fields edit" onsubmit={(event) => updateAudience(event, asset.id)}>
                <AudienceFields bind:audience bind:characterId {characters} disabled={writing} />
                <div class="actions">
                  <button type="submit" class="primary" disabled={writing}>Salva visibilità</button>
                  <button type="button" disabled={writing} onclick={() => { editingId = ''; }}>Annulla</button>
                </div>
              </form>
            {:else if canManage && deletingId === asset.id}
              <div class="confirm">
                <p>Eliminare «{asset.name}» per tutti?</p>
                <div class="actions">
                  <button class="danger" type="button" disabled={writing} onclick={() => void remove(asset.id)}>Elimina allegato</button>
                  <button type="button" disabled={writing} onclick={() => { deletingId = ''; }}>Annulla</button>
                </div>
              </div>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
  {/if}

  {#if canManage && current}
    {#if mutationError}<p class="error" role="alert">{mutationError}</p>{/if}
    {#if message}<p role="status">{message}</p>{/if}
  {/if}
</div>

<style>
  .asset-workspace, .upload {
    display: grid;
    gap: 1rem;
    justify-items: start;
  }

  .asset-workspace p { margin: 0; color: var(--muted); }
  .asset-workspace .error { color: #ffb1ad; }

  .upload, .asset-list { width: 100%; }

  .upload {
    padding: clamp(1rem, 3vw, 1.4rem);
    border: 1px solid var(--border);
    border-radius: .85rem;
    background: var(--surface);
  }

  h3 { margin: 0 0 .25rem; font-size: 1.05rem; }
  .upload p { font-size: .9rem; }

  .file {
    display: grid;
    gap: .35rem;
    width: 100%;
    max-width: 31rem;
    color: var(--muted);
    font-size: .9rem;
  }

  input[type='file'] {
    max-width: 100%;
    min-height: 2.75rem;
    padding: .25rem;
    border: 1px solid var(--border);
    border-radius: .45rem;
    background: #17141e;
    font: inherit;
  }

  input[type='file']::file-selector-button {
    margin-inline-end: .6rem;
    min-height: 2.25rem;
    border: 1px solid var(--border);
    border-radius: .35rem;
    background: #302939;
    color: #f7eee8;
    font: inherit;
    cursor: pointer;
  }

  .fields {
    display: flex;
    flex-wrap: wrap;
    gap: .75rem;
    align-items: end;
    width: 100%;
  }

  .asset-list {
    margin: 0;
    padding: 0;
    list-style: none;
    border: 1px solid var(--border);
    border-radius: .85rem;
    background: #1b1723;
  }

  .asset-list li { padding: .8rem 1rem; }
  .asset-list li + li { border-top: 1px solid var(--border); }

  .asset-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: .6rem 1rem;
  }

  .asset-details {
    display: grid;
    min-width: 0;
    gap: .2rem;
    overflow-wrap: anywhere;
  }

  .asset-details span { color: var(--muted); font-size: .86rem; }

  .actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: .4rem;
  }

  button, .button {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-height: 2.75rem;
    border: 1px solid var(--border);
    border-radius: .45rem;
    background: #24202c;
    padding: .45rem .75rem;
    color: #f7eee8;
    font-size: .88rem;
    text-decoration: none;
  }

  button:hover, .button:hover { background: #383044; }
  button:disabled { opacity: .6; cursor: default; }
  .primary { background: var(--gold); border-color: var(--gold); color: #211721; font-weight: 700; }
  .primary:hover { background: #ffd2ad; }
  .danger { border-color: #9c5457; color: #ffb1ad; }
  input:focus-visible, .button:focus-visible { outline: 2px solid #ffe4b9; outline-offset: 3px; }

  .preview, .edit, .confirm {
    margin-top: .75rem;
    padding-top: .75rem;
    border-top: 1px solid var(--border);
  }

  .preview img {
    display: block;
    max-width: 100%;
    max-height: 65vh;
    object-fit: contain;
    border-radius: .35rem;
  }

  .confirm { display: flex; flex-wrap: wrap; align-items: center; gap: .65rem; }
  .empty { padding: .7rem 0; }

  @media (max-width: 32rem) {
    .fields { display: grid; }
    .fields .primary { justify-self: start; }
  }
</style>
