<script lang="ts">
  import { untrack } from 'svelte';
  import { blankContent, contentKinds, contentPayload, type Content, type DocumentView, type Page } from '../model';
  import type { Asset } from '../../assets/assets';
  import { campaignPath } from '../../campaigns/api';
  import { api } from '../../ui/api';
  import { message, read } from '../api';
  import ContentAttachments from '../ContentAttachments.svelte';
  import Icon from '../../ui/Icon.svelte';

  let { campaignId, params, imageOnly = false, libraryOnly = false, onChange }: {
    campaignId: string;
    params: Record<string, unknown>;
    imageOnly?: boolean;
    libraryOnly?: boolean;
    onChange: (changes: Record<string, unknown>) => void;
  } = $props();
  type Inline = { title?: string; kind?: Content['kind']; markdown?: string; assetIds?: string[]; references?: Content['references'] };
  let emptyMode = $state<'inline' | 'library'>('inline');
  const mode = $derived(imageOnly || libraryOnly || params.documentId ? 'library'
    : params.document ? 'inline' : params.waitForCompletion ? 'library' : emptyMode);
  let q = $state(''), docs = $state<DocumentView[]>([]), selected = $state<DocumentView>(), assets = $state<Asset[]>([]);
  let finding = $state(false), error = $state('');
  let observed = $derived((params.document ?? {}) as Inline);
  let inline = $derived<Content>({
    ...blankContent(),
    title: observed.title ?? '', kind: observed.kind ?? 'markdown', markdown: observed.markdown ?? '',
    assets: (Array.isArray(observed.assetIds) ? observed.assetIds : []).map((id) => assets.find((asset) => asset.id === id) ?? { id, name: 'Allegato', mediaType: 'application/octet-stream', sizeBytes: 0 }),
    references: Array.isArray(observed.references) ? observed.references : [],
  });
  $effect(() => {
    if (mode !== 'inline') return;
    const ctl = new AbortController();
    api<{ assets: Asset[] }>(campaignPath(campaignId) + '/assets', { signal: ctl.signal }).then((result) => {
      if (!ctl.signal.aborted) assets = result.assets;
    }).catch((failure) => { if (!ctl.signal.aborted) error = message(failure); });
    return () => ctl.abort();
  });
  $effect(() => {
    if (mode !== 'library') return;
    const ctl = new AbortController();
    const filter = new URLSearchParams({ q: q.trim(), limit: '12' });
    if (imageOnly) filter.set('kind', 'image');
    else if (params.waitForCompletion) filter.set('kind', 'sequence');
    finding = true;
    error = '';
    const timer = setTimeout(() => {
      read<Page<DocumentView>>(campaignId, '/library?' + filter, ctl.signal).then((result) => {
        if (!ctl.signal.aborted) docs = result.items.filter((item) => imageOnly ? item.content.kind === 'image' : params.waitForCompletion ? item.content.kind === 'sequence' : item.content.kind !== 'experience');
      }).catch((failure) => { if (!ctl.signal.aborted) error = message(failure); }).finally(() => { if (!ctl.signal.aborted) finding = false; });
    }, 140);
    return () => { clearTimeout(timer); ctl.abort(); };
  });
  $effect(() => {
    const id = params.documentId;
    if (mode !== 'library' || typeof id !== 'string') { selected = undefined; return; }
    const ctl = new AbortController();
    if (untrack(() => selected?.id) !== id) selected = undefined;
    read<DocumentView>(campaignId, '/library/' + encodeURIComponent(id), ctl.signal).then((result) => {
      if (!ctl.signal.aborted) selected = result;
    }).catch((failure) => { if (!ctl.signal.aborted) error = message(failure); });
    return () => ctl.abort();
  });
  function update(content: Content) {
    const linked = content.references.filter((reference) => reference.type === 'compendium');
    onChange({ document: contentPayload({ ...content, references: linked }), documentId: undefined, versionId: undefined });
  }
  function switchMode(next: 'inline' | 'library') {
    if (next === mode) return;
    emptyMode = next;
    if (next === 'inline') onChange({ document: contentPayload(blankContent()), documentId: undefined, versionId: undefined });
    else onChange({ document: undefined, documentId: undefined, versionId: undefined });
  }
</script>

{#if !imageOnly && !libraryOnly}
  <div class="ne-segments" aria-label="Origine del contenuto">
    <button type="button" aria-pressed={mode === 'inline'} onclick={() => switchMode('inline')}>In questo blocco</button>
    <button type="button" aria-pressed={mode === 'library'} onclick={() => switchMode('library')}>Dalla libreria</button>
  </div>
{/if}
{#if mode === 'inline' && !imageOnly && !libraryOnly}
  <label>Titolo in Diretta<input maxlength="160" value={inline.title} oninput={(event) => update({ ...inline, title: event.currentTarget.value })} /></label>
  <label>Formato<select aria-label="Formato" value={inline.kind} onchange={(event) => update({ ...inline, kind: event.currentTarget.value as Content['kind'] })}>
    {#each Object.entries(contentKinds).filter(([id]) => !['sequence', 'experience'].includes(id)) as [id, label]}
      <option value={id}>{label}</option>
    {/each}
  </select></label>
  <label>{inline.kind === 'text' ? 'Testo' : 'Testo Markdown'}<textarea rows="5" maxlength="40000" value={inline.markdown} oninput={(event) => update({ ...inline, markdown: event.currentTarget.value })}></textarea></label>
  <ContentAttachments {campaignId} isDm bind:content={() => inline, update} compendiumOnly />
{:else}
  {#if selected}
    <div class="ne-picked-doc"><Icon name="book-open" /><strong>{selected.content.title}</strong>
      <button type="button" class="n-link" onclick={() => onChange({ documentId: undefined, versionId: undefined })}>Cambia</button>
    </div>
    <label>Revisione<select aria-label="Revisione" value={params.versionId ?? ''} onchange={(event) => onChange({ versionId: event.currentTarget.value || undefined })}>
      <option value="">Scegli una revisione</option>
      <option value={selected.revision}>Bozza corrente</option>
      {#each selected.revisions ?? [] as version (version.id)}
        <option value={version.id}>{new Date(version.createdAt).toLocaleString('it')}</option>
      {/each}
    </select></label>
  {:else}
    {#if params.waitForCompletion && !selected}<p class="ne-interaction-info">Scegli una sequenza multimediale dalla Libreria e la revisione da riprodurre.</p>{/if}
    <label>{imageOnly ? 'Cerca un’immagine della libreria' : 'Cerca nella libreria'}<input type="search" placeholder="Titolo del contenuto" bind:value={q} /></label>
    <div class="ne-doc-options">
      {#each docs as doc (doc.id)}
        <button type="button" onclick={() => { selected = doc; onChange({ document: undefined, documentId: doc.id, versionId: doc.revision }); }}>
          <Icon name="book-open" size={16} /><span><strong>{doc.content.title}</strong><small>{contentKinds[doc.content.kind]}</small></span><Icon name="chevron-right" size={16} />
        </button>
      {:else}<p class="n-empty">{finding ? 'Ricerca…' : 'Nessun contenuto disponibile.'}</p>{/each}
    </div>
  {/if}
{/if}
{#if error}<p class="campaign-problem" role="alert">{error}</p>{/if}
