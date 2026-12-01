<script lang="ts">
  import { tick } from 'svelte';
  import { api, ApiError } from '../../ui/api';
  import { catalogError } from '../api';
  import { kindLabel } from './fields/schema';
  import { entryName, originReleaseIds, publicationRequest, slug, sourcePattern } from './model';
  import type { Draft, Release, Review, Scope, Source } from './model';

  let { path, drafts, releases, activeReleaseIds, canPublishInstance, onPublished, onBusy }: {
    path: string;
    drafts: Draft[];
    releases: Release[];
    activeReleaseIds: string[];
    canPublishInstance: boolean;
    onPublished: () => void;
    onBusy: (busy: boolean) => void;
  } = $props();

  let packName = $state('');
  let packId = $state('');
  let automaticId = $state(true);
  let packVersion = $state('1.0.0');
  let scope = $state<Scope>('campaign');
  let selectedIds = $state<string[]>([]);
  let manualDependencyIds = $state<string[]>([]);
  let sourceDetails = $state<Record<string, Source>>({});
  let busy = $state<'review' | 'publish' | null>(null);
  let problem = $state('');
  let reviewed = $state<{key: string; report: Review}>();
  let published = $state<{name: string; version: string}>();
  let reportHeading = $state<HTMLHeadingElement>();
  let publicationHeading = $state<HTMLHeadingElement>();

  const availableDrafts = $derived(drafts.filter((draft) => !draft.publishedReleaseId));
  const selected = $derived(availableDrafts.filter((draft) => selectedIds.includes(draft.id)));
  const sourceIds = $derived([...new Set(selected.map(({entry}) => entry.source))]);
  const needsSource = $derived(sourceIds.includes(''));
  const sources = $derived(sourceIds.filter(Boolean).map(resolveSource));
  const requiredDependencies = $derived(originReleaseIds(selected));
  const activeReleases = $derived(releases.filter(({id}) => activeReleaseIds.includes(id)));
  const dependencies = $derived(activeReleases
    .filter(({id}) => manualDependencyIds.includes(id) || requiredDependencies.has(id))
    .map(({packId, version}) => ({id: packId, version})));
  const missingDependency = $derived([...requiredDependencies].some((id) => !activeReleases.some((release) => release.id === id)));
  const editing = $derived(Boolean(packName || packId || selectedIds.length || manualDependencyIds.length));
  const packPattern = `${sourcePattern}(?:[.]${sourcePattern})*`;
  const request = $derived(publicationRequest(selected, {
    id: packId.trim(), name: packName.trim(), version: packVersion.trim(), scope, sources, dependencies,
  }));
  const requestKey = $derived(JSON.stringify(request));
  const activeReview = $derived(reviewed?.key === requestKey ? reviewed?.report : undefined);
  const reviewName = $derived(selected.length === 1 ? '1 voce selezionata' : `${selected.length} voci selezionate`);

  function beforeUnload(event: BeforeUnloadEvent) {
    if (editing) event.preventDefault();
  }

  function resolveSource(id: string): Source {
    for (const release of releases) {
      const match = release.sources.find((source) => source.id === id);
      if (match) return sourceDetails[id] ?? match;
    }
    return sourceDetails[id] ?? {id, name: '', edition: 'system', family: id};
  }

  function changeSource(id: string, change: Partial<Source>) {
    sourceDetails[id] = {...resolveSource(id), ...change};
  }

  async function review(event: SubmitEvent) {
    event.preventDefault();
    if (busy || !selected.length || missingDependency || needsSource) return;
    published = undefined;
    reviewed = undefined;
    problem = '';
    busy = 'review';
    onBusy(true);
    const key = requestKey;
    try {
      const report = await api<Review>(`${path}/review`, {method: 'POST', body: JSON.parse(key)});
      reviewed = {key, report};
      await tick();
      reportHeading?.focus();
    } catch (error) {
      problem = error instanceof ApiError && error.status === 409
        ? 'Una delle bozze è cambiata. Torna alle bozze e riapri il manuale per aggiornare le versioni.'
        : catalogError(error, 'Impossibile verificare il manuale.');
    } finally {
      busy = null;
      onBusy(false);
    }
  }

  async function publish() {
    if (busy || !activeReview?.valid) return;
    problem = '';
    busy = 'publish';
    onBusy(true);
    const body = JSON.parse(requestKey) as typeof request;
    try {
      await api<{releaseId: string}>(`${path}/publish`, {method: 'POST', body});
      published = {name: body.manifest.name, version: body.manifest.version};
      selectedIds = [];
      manualDependencyIds = [];
      sourceDetails = {};
      packName = '';
      packId = '';
      packVersion = '1.0.0';
      automaticId = true;
      scope = 'campaign';
      reviewed = undefined;
      onPublished();
      await tick();
      publicationHeading?.focus();
    } catch (error) {
      reviewed = undefined;
      problem = error instanceof ApiError && (error.status === 409 || error.status === 422)
        ? error.detail ?? 'Le versioni selezionate sono cambiate. Verifica di nuovo il manuale.'
        : catalogError(error, 'Impossibile pubblicare il manuale.');
    } finally {
      busy = null;
      onBusy(false);
    }
  }
</script>

<svelte:window onbeforeunload={beforeUnload} />

{#if published}
  <section class="brew-result" aria-labelledby="brew-published-title">
    <h3 id="brew-published-title" tabindex="-1" bind:this={publicationHeading}>Manuale pubblicato</h3>
    <p role="status">{published.name} · {published.version}. Seleziona questa versione nei manuali della campagna per attivarla.</p>
  </section>
{/if}

{#if availableDrafts.length}
  <form class="brew-flow" data-pwa-update-blocked={editing ? '' : undefined} onsubmit={review}>
    <fieldset class="brew-reset brew-flow" disabled={busy !== null}>
      <div class="brew-section">
        <h3>Manuale</h3>
        <div class="brew-grid">
          <label class="shell-field">
            Nome del manuale
            <input required value={packName} oninput={(event) => {
              packName = event.currentTarget.value;
              if (automaticId) packId = slug(packName);
            }} />
          </label>
          <label class="shell-field">
            Identificativo del manuale
            <input required maxlength="256" value={packId} pattern={packPattern} oninput={(event) => {
              automaticId = false;
              packId = event.currentTarget.value;
            }} />
          </label>
          <label class="shell-field">
            Versione
            <input required maxlength="256" bind:value={packVersion} placeholder="1.0.0" />
          </label>
          <label class="shell-field">
            Disponibilità
            <select bind:value={scope}>
              <option value="campaign">Questa campagna</option>
              {#if canPublishInstance}
                <option value="instance">Tutte le campagne</option>
              {/if}
            </select>
          </label>
        </div>
      </div>

      <div class="brew-section">
        <h3>Bozze da includere</h3>
        <p class="shell-hint">{reviewName}</p>
        <ul class="brew-checks">
          {#each availableDrafts as draft (draft.id)}
            <li>
              <label>
                <input type="checkbox" value={draft.id} bind:group={selectedIds} />
                <span>
                  <strong>{entryName(draft.entry)}</strong>
                  <small>{kindLabel(draft.entry.kind)} · {draft.entry.visibility === 'public' ? 'Partecipanti' : 'Solo Dungeon Master'}</small>
                  {#if draft.provenance}<small>Variante · {draft.entry.id}</small>{/if}
                </span>
              </label>
            </li>
          {/each}
        </ul>
        {#if needsSource}<p class="shell-alert">Assegna una fonte a ogni bozza selezionata.</p>{/if}
      </div>

      {#if sources.length}
        <div class="brew-section">
          <h3>Fonti del manuale</h3>
          {#each sources as source (source.id)}
            <fieldset class="brew-subsection">
              <legend>{source.id}</legend>
              <div class="brew-grid">
                <label class="shell-field">
                  Nome della fonte
                  <input required value={source.name} oninput={(event) => changeSource(source.id, {name: event.currentTarget.value})} />
                </label>
                <label class="shell-field">
                  Edizione della fonte
                  <select value={source.edition} onchange={(event) => changeSource(source.id, {edition: event.currentTarget.value as Source['edition']})}>
                    <option value="system">Indipendente dall’edizione</option>
                    <option value="2014">2014</option>
                    <option value="2024">2024</option>
                  </select>
                </label>
                <label class="shell-field">
                  Famiglia della fonte
                  <input required value={source.family} pattern={sourcePattern} oninput={(event) => changeSource(source.id, {family: event.currentTarget.value})} />
                </label>
              </div>
            </fieldset>
          {/each}
        </div>
      {/if}

      <div class="brew-section">
        <h3>Dipendenze</h3>
        {#if activeReleases.length}
          <p class="shell-hint">Seleziona le versioni dei manuali usate dalle voci e dai loro riferimenti.</p>
          <ul class="brew-checks">
            {#each activeReleases as release (release.id)}
              <li>
                <label>
                  {#if requiredDependencies.has(release.id)}
                    <input type="checkbox" checked disabled />
                  {:else}
                    <input type="checkbox" value={release.id} bind:group={manualDependencyIds} />
                  {/if}
                  <span>
                    <strong>{release.name} · {release.version}</strong>
                    <small>{requiredDependencies.has(release.id) ? 'Origine di una voce duplicata' : release.packId}</small>
                  </span>
                </label>
              </li>
            {/each}
          </ul>
        {:else}
          <p class="shell-hint">Nessun manuale attivo da usare come dipendenza.</p>
        {/if}
        {#if missingDependency}
          <p class="shell-alert">Una voce duplicata richiede la versione originale. Attivala in Manuali prima di verificare il pacchetto.</p>
        {/if}
      </div>

      <div class="shell-actions">
        <button class="shell-button shell-primary" type="submit" disabled={!selected.length || missingDependency || needsSource}>
          {busy === 'review' ? 'Verifica in corso…' : 'Verifica manuale'}
        </button>
      </div>
    </fieldset>
  </form>
{:else if !published}
  <p class="shell-hint">Crea e salva almeno una bozza per preparare un manuale.</p>
{/if}

{#if problem}<p class="shell-alert" role="alert">{problem}</p>{/if}

{#if activeReview}
  <section class="brew-result" aria-labelledby="brew-review-title">
    <h3 id="brew-review-title" tabindex="-1" bind:this={reportHeading}>
      {activeReview.valid ? 'Manuale pronto per la pubblicazione' : 'Problemi da correggere'}
    </h3>
    {#if activeReview.diagnostics.length}
      <ul class="brew-diagnostics">
        {#each activeReview.diagnostics as diagnostic}
          {@const index = diagnostic.path.match(/^\/entries\/(\d+)(?:\/|$)/)?.[1]}
          {@const entry = index !== undefined ? activeReview.entries[Number(index)] : undefined}
          <li>
            {#if entry}<strong>{entryName(entry)}</strong>{/if}
            {#if diagnostic.path}<code>{diagnostic.path}</code>{/if}
            <p>{diagnostic.message}</p>
          </li>
        {/each}
      </ul>
    {/if}
    {#if activeReview.valid}
      <p>La versione {packVersion} sarà immutabile dopo la pubblicazione.</p>
      <ul class="brew-review-entries">
        {#each activeReview.entries as entry (entry.id)}
          <li>
            {entryName(entry)} · {kindLabel(entry.kind)} · revisione {entry.revision}
            <small>{entry.visibility === 'public' ? 'Partecipanti' : 'Solo Dungeon Master'}</small>
          </li>
        {/each}
      </ul>
      <button class="shell-button shell-primary" type="button" disabled={busy !== null} onclick={publish}>
        {busy === 'publish' ? 'Pubblicazione in corso…' : 'Pubblica versione'}
      </button>
    {/if}
  </section>
{/if}
