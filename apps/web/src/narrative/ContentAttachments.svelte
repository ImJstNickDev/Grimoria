<script lang="ts">
  import { acceptedFiles, asBase64, maxBytes, mediaType, type Asset } from '../assets/assets';
  import { campaignPath } from '../campaigns/api';
  import { readLanguage, searchCatalog, type CatalogItem } from '../catalog/api';
  import { api } from '../ui/api';
  import { message, read } from './api';
  import { type Content, type Page, type Publication } from './model';
  let {
    campaignId,
    content = $bindable(),
    revision = 0,
    onUpload,
    stagingPath,
    isDm = false,
    compendiumOnly = false,
  }: {
    campaignId: string;
    content: Content;
    revision?: number;
    onUpload?: (file: File) => Promise<Asset>;
    stagingPath?: string;
    isDm?: boolean;
    compendiumOnly?: boolean;
  } = $props();
  let expanded = $state(false);
  let assets = $state<Asset[]>([]);
  let staged = $state<Asset[]>([]);
  let search = $state('');
  let kind = $state<'compendium' | 'publication'>('compendium');
  let matches = $state<CatalogItem[]>([]);
  let documents = $state<Publication[]>([]);
  let error = $state('');
  let uploading = $state(false);
  const base = $derived(campaignPath(campaignId) + '/assets');
  $effect(() => {
    if (!expanded) return;
    void revision;
    const ctl = new AbortController();
    assets = [];
    staged = [];
    Promise.all([
      api<{ assets: Asset[] }>(base, { signal: ctl.signal }),
      stagingPath ? api<{ assets: Asset[] }>(stagingPath, { signal: ctl.signal }) : Promise.resolve({ assets: [] }),
    ])
      .then(([available, pending]) => {
        if (!ctl.signal.aborted) {
          assets = onUpload ? available.assets : available.assets.filter((asset) => asset.audience === 'private');
          staged = pending.assets;
        }
      })
      .catch((e) => {
        if (!ctl.signal.aborted) error = message(e);
      });
    return () => ctl.abort();
  });
  $effect(() => {
    const q = search.trim(),
      type = kind,
      id = campaignId;
    matches = [];
    documents = [];
    if (!expanded || !q) return;
    const ctl = new AbortController();
    const timer = setTimeout(async () => {
      try {
        if (type === 'compendium') {
          const { language } = await readLanguage(id, ctl.signal);
          const result = await searchCatalog(id, { q, kind: '', source: '', offset: 0 }, language, ctl.signal);
          if (!ctl.signal.aborted) matches = result.items;
        } else {
          const result = await read<Page<Publication>>(
            id,
            (isDm ? '/publications?' : '/inventory?') + new URLSearchParams({ q, limit: '20' }),
            ctl.signal,
          );
          if (!ctl.signal.aborted) documents = result.items;
        }
      } catch (e) {
        if (!ctl.signal.aborted) error = message(e);
      }
    }, 180);
    return () => {
      clearTimeout(timer);
      ctl.abort();
    };
  });
  async function upload(file: File | undefined) {
    if (!file) return;
    error = '';
    const mime = mediaType(file);
    if (!mime || file.size < 1 || file.size > maxBytes) {
      error = 'Scegli un’immagine, un PDF o un file di testo fino a 5 MiB.';
      return;
    }
    uploading = true;
    try {
      const asset = onUpload
        ? await onUpload(file)
        : await api<Asset>(base, {
            method: 'POST',
            body: { name: file.name, mediaType: mime, content: await asBase64(file), audience: 'private' },
          });
      if (stagingPath) staged = [...staged, asset];
      else assets = [...assets, asset];
      content.assets = [...content.assets, asset];
    } catch (e) {
      error = message(e);
    } finally {
      uploading = false;
    }
  }
  async function removeAsset(id: string) {
    try {
      if (stagingPath && staged.some((item) => item.id === id)) {
        await api(stagingPath + '/' + encodeURIComponent(id), { method: 'DELETE' });
        staged = staged.filter((item) => item.id !== id);
      }
      content.assets = content.assets.filter((item) => item.id !== id);
    } catch (e) {
      error = message(e);
    }
  }
</script>

<details class="n-tools" bind:open={expanded}>
  <summary>Allegati e riferimenti ({content.assets.length + content.references.length})</summary>
  <div class="n-stack">
    <label>
      Allegato della campagna<select
        value=""
        onchange={({ currentTarget }) => {
          const asset = assets.find((a) => a.id === currentTarget.value);
          if (asset) content.assets = [...content.assets, asset];
          currentTarget.value = '';
        }}
      >
        <option value="">
          Scegli un allegato
        </option>{#each assets.filter((a) => !content.assets.some((used) => used.id === a.id)) as a}<option
            value={a.id}
          >
            {a.name}
          </option>{/each}
      </select>
    </label>
    <label>
      Carica un allegato privato<input
        type="file"
        accept={acceptedFiles}
        disabled={uploading}
        onchange={(e) => {
          void upload(e.currentTarget.files?.[0]);
          e.currentTarget.value = '';
        }}
      />
    </label>
    {#each staged.filter((a) => !content.assets.some((used) => used.id === a.id)) as a (a.id)}
      <div class="n-actions">
        <span>{a.name}</span>
        <button type="button" onclick={() => (content.assets = [...content.assets, a])}>Allega</button>
        <button type="button" onclick={() => removeAsset(a.id)}>Scarta caricamento</button>
      </div>
    {/each}
    {#if content.assets.length}<ul class="n-list">
        {#each content.assets as a}<li>
            <span>{a.name}</span><button type="button" onclick={() => removeAsset(a.id)}> Rimuovi </button>
          </li>{/each}
      </ul>{/if}
    {#if !compendiumOnly}<label>
      Riferimento<select bind:value={kind}>
        <option value="compendium">Compendium</option><option value="publication">Inventario narrativo</option>
      </select>
    </label>{/if}
    <label>Cerca {compendiumOnly ? 'nel Compendium' : 'riferimento'}<input type="search" bind:value={search} /></label>
    {#each matches as item}<button
        class="n-result"
        type="button"
        disabled={content.references.some(
          (r) =>
            r.type === 'compendium' &&
            r.entryId === item.id &&
            r.releaseId === item.releaseId &&
            r.revision === item.revision,
        )}
        onclick={() => {
          content.references = [
            ...content.references,
            {
              type: 'compendium',
              entryId: item.id,
              releaseId: item.releaseId,
              revision: item.revision,
              title: item.name,
            },
          ];
          search = '';
        }}
      >
        {item.name} · {item.sourceName}
      </button>{/each}
    {#each documents as item}<button
        class="n-result"
        type="button"
        disabled={content.references.some((r) => r.type === 'publication' && r.publicationId === item.id)}
        onclick={() => {
          content.references = [
            ...content.references,
            { type: 'publication', publicationId: item.id, title: item.content.title },
          ];
          search = '';
        }}
      >
        {item.content.title}
      </button>{/each}
    {#if content.references.length}<ul class="n-list">
        {#each content.references as ref, i}<li>
            <span>{ref.title}</span><button
              type="button"
              onclick={() => (content.references = content.references.filter((_, index) => index !== i))}
            >
              Rimuovi
            </button>
          </li>{/each}
      </ul>{/if}
    {#if error}<p class="campaign-problem" role="alert">{error}</p>{/if}
  </div>
</details>
