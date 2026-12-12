<script lang="ts">
  import { tick } from 'svelte';
  import { latestRequest } from '../campaigns/view';
  import { authorizedIllustrationUrl, catalogError, languageNames, pageSize, readEntry, relationName, readLanguage, saveLanguage, searchCatalog } from './api';
  import EntryIllustration from './EntryIllustration.svelte';
  import EntryFacts from './EntryFacts.svelte';
  import CatalogTable from './CatalogTable.svelte';
  import CatalogSceneLink from './CatalogSceneLink.svelte';
  import EntryRevelations from './EntryRevelations.svelte';
  import { kindLabel } from './homebrew/fields/schema';
  import type { CombatSceneContext } from '../combat/api';
  import type { CatalogDetail, CatalogItem, EntryTarget, Language, SearchFilters, SearchResult } from './api';

  let { campaignId, revision, target = $bindable(), onDuplicate, onBack, onOpenCombatScene, sceneRevision = 0 }: {
    campaignId: string;
    revision: number;
    target?: EntryTarget;
    onDuplicate?: (entry: CatalogItem) => void;
    onBack?: () => void;
    onOpenCombatScene?: (scene: CombatSceneContext) => void;
    sceneRevision?: number;
  } = $props();

  const languageReads = latestRequest();
  const languageWrites = latestRequest();
  const searches = latestRequest();
  const details = latestRequest();

  let language = $state<Language>();
  let writingLanguage = $state(false);
  let languageProblem = $state('');
  let languageRetry = $state(0);
  let q = $state('');
  let kind = $state('');
  let source = $state('');
  let offset = $state(0);
  let searchRetry = $state(0);
  let result = $state<SearchResult>();
  let facets = $state<SearchResult['facets']>();
  let searchProblem = $state('');
  let detail = $state<CatalogDetail>();
  let detailProblem = $state('');
  let detailRetry = $state(0);
  let unavailableIllustrations = $state(new Set<string>());
  let queryInput = $state<HTMLInputElement>();
  let backButton = $state<HTMLButtonElement>();
  let detailHeading = $state<HTMLHeadingElement>();
  let resultsCount = $state<HTMLParagraphElement>();
  let focusResults = false;
  let returnTo: HTMLButtonElement | undefined;

  async function loadLanguage(id: string) {
    const request = languageReads.begin();
    languageProblem = '';
    try {
      const current = await readLanguage(id, request.signal);
      if (request.current()) language = current.language;
    } catch (error) {
      if (request.current()) languageProblem = catalogError(error, 'Impossibile leggere la lingua del Compendium.');
    }
  }

  async function changeLanguage(event: Event & {currentTarget: EventTarget & HTMLSelectElement}) {
    const select = event.currentTarget;
    const value = select.value as Language;
    if (writingLanguage || !language || value === language) return;
    const request = languageWrites.begin();
    writingLanguage = true;
    languageProblem = '';
    try {
      const result = await saveLanguage(campaignId, value, request.signal);
      if (request.current()) language = result.language;
    } catch (error) {
      if (request.current()) {
        select.value = language;
        languageProblem = catalogError(error, 'Impossibile salvare la lingua. Riprova.');
      }
    } finally {
      if (request.current()) writingLanguage = false;
    }
  }

  function turnPage(amount: number) {
    focusResults = true;
    offset += amount;
  }

  async function search(id: string, filters: SearchFilters, selectedLanguage: Language, request: ReturnType<typeof searches.begin>) {
    try {
      const found = await searchCatalog(id, filters, selectedLanguage, request.signal);
      if (!request.current()) return;
      facets = found.facets;
      if (filters.source && !found.facets.sources.some(item => item.id === filters.source)) {
        source = '';
        offset = 0;
      } else if (filters.kind && !found.facets.kinds.includes(filters.kind)) {
        kind = '';
        offset = 0;
      } else if (filters.offset && filters.offset >= found.total) {
        offset = found.total > 0 ? Math.floor((found.total - 1) / pageSize) * pageSize : 0;
      } else {
        result = found;
        if (focusResults) {
          focusResults = false;
          await tick();
          if (request.current()) resultsCount?.focus();
        }
      }
    } catch (error) {
      if (request.current()) searchProblem = catalogError(error, 'Impossibile caricare il Compendium.');
    }
  }

  async function loadDetails(id: string, entry: EntryTarget, selectedLanguage: Language) {
    const request = details.begin();
    try {
      const found = await readEntry(id, entry, selectedLanguage, request.signal);
      if (!request.current()) return;
      detail = found;
      await tick();
      if (request.current()) detailHeading?.focus();
    } catch (error) {
      if (!request.current()) return;
      detailProblem = catalogError(error, 'Impossibile aprire questa voce.');
      await tick();
      if (request.current()) backButton?.focus();
    }
  }

  function invalidateIllustratedDetail(url: string) {
    if (unavailableIllustrations.has(url)) return;
    unavailableIllustrations = new Set([...unavailableIllustrations, url]);
    details.cancel();
    searches.cancel();
    detail = undefined;
    facets = undefined;
    result = undefined;
    detailRetry += 1;
    searchRetry += 1;
  }

  function openItem(item: CatalogItem, button: HTMLButtonElement) {
    returnTo = button;
    target = { entryId: item.id };
  }

  async function closeDetails() {
    const focusTarget = returnTo;
    returnTo = undefined;
    target = undefined;
    detail = undefined;
    detailProblem = '';
    await tick();
    if (focusTarget?.isConnected) focusTarget.focus();
    else if (onBack) onBack();
    else queryInput?.focus();
  }

  $effect(() => {
    const id = campaignId;
    void languageRetry;
    void loadLanguage(id);
    return languageReads.cancel;
  });
  $effect(() => () => languageWrites.cancel());

  $effect(() => {
    void revision;
    facets = undefined;
    offset = 0;
  });

  $effect(() => {
    const id = campaignId;
    const preference = language;
    const filters = { q, kind, source, offset };
    void revision;
    void searchRetry;
    result = undefined;
    searchProblem = '';
    if (!preference) return;
    const request = searches.begin();
    const timer = window.setTimeout(() => search(id, filters, preference, request), 180);
    return () => {
      window.clearTimeout(timer);
      searches.cancel();
    };
  });

  $effect(() => {
    void campaignId;
    void target;
    void revision;
    unavailableIllustrations = new Set();
  });

  $effect(() => {
    const id = campaignId;
    const entry = target;
    const preference = language;
    void revision;
    void detailRetry;
    detail = undefined;
    detailProblem = '';
    if (!entry || !preference) return;
    void loadDetails(id, entry, preference);
    return details.cancel;
  });
</script>

<section class="catalog-stack" aria-label="Consultazione del Compendium">
  <div class="catalog-panel" hidden={target !== undefined}>
    <div class="catalog-filters">
      <label class="shell-field catalog-query">
        Cerca nel Compendium
        <input bind:this={queryInput} bind:value={q} type="search" autocomplete="off" data-op-ignore
          placeholder="Nome o alias" oninput={() => { offset = 0; }} />
      </label>
      <label class="shell-field">
        Categoria
        <select bind:value={kind} onchange={() => { offset = 0; }}>
          <option value="">Tutte le categorie</option>
          {#if kind && !facets?.kinds.includes(kind)}<option value={kind}>Categoria selezionata</option>{/if}
          {#each facets?.kinds ?? [] as item (item)}<option value={item}>{kindLabel(item)}</option>{/each}
        </select>
      </label>
      <label class="shell-field">
        Fonte
        <select bind:value={source} onchange={() => { offset = 0; }}>
          <option value="">Tutte le fonti</option>
          {#if source && !facets?.sources.some(item => item.id === source)}<option value={source}>Fonte selezionata</option>{/if}
          {#each facets?.sources ?? [] as item (item.id)}<option value={item.id}>{item.name}</option>{/each}
        </select>
      </label>
      <label class="shell-field">
        Lingua del Compendium
        <select value={language ?? ''} onchange={changeLanguage} disabled={!language || writingLanguage}>
          {#if !language}<option value="">—</option>{/if}
          <option value="it">Italiano</option>
          <option value="en">Inglese</option>
        </select>
      </label>
    </div>
    {#if languageProblem}
      <p class="shell-alert" role="alert">{languageProblem}</p>
      {#if !language}
        <div class="catalog-actions"><button type="button" class="shell-button" onclick={() => { languageRetry += 1; }}>Riprova</button></div>
      {/if}
    {/if}
  </div>

  <div class="catalog-stack" hidden={target !== undefined}>
    {#if searchProblem}
      <p class="shell-alert" role="alert">{searchProblem}</p>
      <div class="catalog-actions"><button type="button" class="shell-button" onclick={() => { searchRetry += 1; }}>Riprova</button></div>
    {:else if result}
      <p class="catalog-muted" role="status" tabindex="-1" bind:this={resultsCount}>
        {result.total === 0 ? 'Nessuna voce trovata.' : result.total === 1 ? '1 voce trovata' : `${result.total} voci trovate`}
      </p>
      {#if result.items.length}
        <ul class="catalog-list catalog-results-list">
          {#each result.items as item (item.id)}
            <li>
              <button type="button" class="shell-button catalog-result" onclick={event => openItem(item, event.currentTarget)}>
                <strong lang={item.language}>{item.name}</strong>
                <span class="catalog-muted">{kindLabel(item.kind)} · {item.sourceName} · {languageNames[item.language] ?? item.language}</span>
                <span class="catalog-result-arrow" aria-hidden="true">→</span>
              </button>
            </li>
          {/each}
        </ul>
      {/if}
      {#if result.total > pageSize}
        <div class="catalog-actions">
          <button type="button" class="shell-button" disabled={offset === 0} onclick={() => turnPage(-pageSize)}>Precedenti</button>
          <span class="catalog-muted">{offset + 1}–{offset + result.items.length} di {result.total}</span>
          <button type="button" class="shell-button" disabled={offset + pageSize >= result.total} onclick={() => turnPage(pageSize)}>Successive</button>
        </div>
      {/if}
    {:else if !languageProblem}
      <p class="catalog-muted" role="status">Caricamento delle voci…</p>
    {/if}
  </div>

  {#if target}
    <article class="catalog-panel catalog-entry" aria-label="Dettaglio della voce">
      <div class="catalog-actions">
        <button type="button" class="shell-button shell-plain" bind:this={backButton} onclick={closeDetails}>
          <span aria-hidden="true">←</span> {onBack ? 'Torna al confronto' : 'Torna ai risultati'}
        </button>
      </div>
      {#if detail && detail.id === target.entryId
        && (!target.releaseId || detail.releaseId === target.releaseId)
        && (target.revision === undefined || detail.revision === target.revision)}
        <div class="catalog-stack">
          <div class="catalog-row">
            <h3 class="catalog-entry-title" lang={detail.language} tabindex="-1" bind:this={detailHeading}>{detail.name}</h3>
            <p class="catalog-muted">{kindLabel(detail.kind)}{detail.visibility === 'dm' ? (onDuplicate ? ' · Riservata al Dungeon Master' : ' · Rivelata a te') : ''}</p>
          </div>
          {#if detail.description}
            <p class="catalog-description reading-prose" lang={detail.language}>{detail.description}</p>
          {/if}
        </div>
        <dl class="catalog-details">
          <div>
            <dt class="catalog-muted">Fonte</dt>
            <dd>{detail.sourceName}{detail.edition === 'system' ? '' : ` · ${detail.edition}`}</dd>
          </div>
          <div>
            <dt class="catalog-muted">Lingua del testo</dt>
            <dd>{languageNames[detail.language] ?? detail.language}
              {detail.language !== language ? ' · traduzione non disponibile' : ''}</dd>
          </div>
          <div>
            <dt class="catalog-muted">Versione</dt>
            <dd>{detail.version} · Revisione {detail.revision}</dd>
          </div>
        </dl>
        {#if detail.kind === 'lore' && onOpenCombatScene}
          <CatalogSceneLink {campaignId} entry={detail} revision={revision + sceneRevision} onOpen={onOpenCombatScene} />
        {/if}
        {#if detail.illustrations?.length}
          <section class="catalog-stack" aria-labelledby="entry-illustrations-heading">
            <h4 id="entry-illustrations-heading">Illustrazioni</h4>
            {#each detail.illustrations as illustration, index (illustration.url)}
              {#if unavailableIllustrations.has(illustration.url)}
                <p class="catalog-muted" role="status">Illustrazione non disponibile.</p>
              {:else}
                <EntryIllustration {illustration} src={authorizedIllustrationUrl(campaignId, detail, index, illustration.url)}
                  onUnavailable={invalidateIllustratedDetail} />
              {/if}
            {/each}
          </section>
        {/if}
        {#if detail.relations.length}
          <div class="catalog-stack">
            <h4>Collegamenti</h4>
            <ul class="catalog-list">
              {#each detail.relations as relation}
                <li class="catalog-row">
                  <button type="button" class="shell-button shell-plain" onclick={() => { target = {entryId: relation.target, releaseId: relation.releaseId, revision: relation.revision}; }}>
                    <span lang={relation.language}>{relation.name ?? relation.target}</span>
                  </button>
                  <span class="catalog-muted">{relationName(relation.kind)}</span>
                </li>
              {/each}
            </ul>
          </div>
        {/if}
        {#if detail.kind === 'table' && (detail.data.physicalLookup || detail.data.notes)}
          {#key `${campaignId}:${detail.releaseId}:${detail.id}:${detail.revision}:${detail.language}`}
            <CatalogTable {campaignId} {detail} {language} />
          {/key}
        {:else if detail.price || Object.keys(detail.data).some(key => key !== 'cost')}
          <EntryFacts data={detail.data} language={detail.language} price={detail.price} />
        {/if}
        {#if onDuplicate && !target.releaseId && detail.visibility === 'dm'}
          {#key `${detail.releaseId}:${detail.id}`}
            <EntryRevelations {campaignId} entryId={detail.id} releaseId={detail.releaseId} />
          {/key}
        {/if}
        {#if onDuplicate && !target.releaseId}
          <div class="catalog-actions">
            <button type="button" class="shell-button" onclick={() => { if (detail) onDuplicate?.(detail); }}>
              Crea variante Homebrew
            </button>
          </div>
        {/if}
      {:else if detailProblem || languageProblem}
        <p class="shell-alert" role="alert">{detailProblem || languageProblem}</p>
      {:else}
        <p class="catalog-muted" role="status">Caricamento della voce…</p>
      {/if}
    </article>
  {/if}
</section>
