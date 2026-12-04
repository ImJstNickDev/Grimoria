<script lang="ts">
  import { tick } from 'svelte';
  import { latestRequest } from '../campaigns/view';
  import { ApiError } from '../ui/api';
  import { catalogError, previewLock, readLock, saveLock } from './api';
  import type { AvailableRelease, CatalogLock, EntryTarget, LockDiff } from './api';

  let { campaignId, revision, onUpdated, onReference, onOpenCharacter }: {
    campaignId: string;
    revision: number;
    onUpdated: () => void;
    onOpenCharacter?: (id: string) => void;
    onReference: (target: EntryTarget, button: HTMLButtonElement) => void;
  } = $props();

  const loads = latestRequest();
  const updates = latestRequest();
  const sameSelection = (left: string[], right: string[]) =>
    left.length === right.length && left.every(id => right.includes(id));
  let lock = $state<CatalogLock>();
  let selected = $state<string[]>([]);
  let preview = $state<LockDiff>();
  let affectedCharacters = $state<[string, string][]>([]);
  let previewButton = $state<HTMLButtonElement>();
  let previewTitle = $state<HTMLHeadingElement>();
  let successMessage = $state<HTMLParagraphElement>();
  let loading = $state(false);
  let busy = $state<'preview' | 'save'>();
  let notice = $state('');
  let problem = $state('');
  let loadProblem = $state('');
  let refresh = $state(0);

  const diffSections = $derived(preview ? [
    { label: 'Aggiunte', entries: preview.added },
    { label: 'Modificate', entries: preview.changed },
    { label: 'Rimosse', entries: preview.removed },
  ] : []);
  const changed = $derived(lock !== undefined && !sameSelection(selected, lock.releaseIds));
  const reviewCharacters = $derived.by(() => {
    const characters = new Map<string, string>();
    for (const conflict of lock?.mechanicsConflicts ?? []) {
      if (conflict.characterId && conflict.characterName) {
        characters.set(conflict.characterId, conflict.characterName);
      }
    }
    return [...characters];
  });
  const groups = $derived.by(() => {
    const packs = new Map<string, AvailableRelease[]>();
    for (const release of lock?.available ?? []) {
      const group = packs.get(release.packId) ?? [];
      group.push(release);
      packs.set(release.packId, group);
    }
    return [...packs.entries()];
  });

  function changeRelease(pack: AvailableRelease[], value: string) {
    selected = selected.filter(id => !pack.some(release => release.id === id));
    if (value) selected.push(value);
    preview = undefined;
    affectedCharacters = [];
    notice = '';
    problem = '';
  }

  async function load(id: string) {
    const request = loads.begin();
    loading = true;
    loadProblem = '';
    try {
      const current = await readLock(id, request.signal);
      if (!request.current()) return;
      if (lock && !sameSelection(lock.releaseIds, current.releaseIds)) affectedCharacters = [];
      if (!changed) selected = current.releaseIds;
      if (preview && !sameSelection(preview.baseReleaseIds, current.releaseIds)) {
        preview = undefined;
        problem = 'I manuali attivi sono cambiati. Ricontrolla la selezione e aggiorna l’anteprima.';
      }
      lock = current;
    } catch (error) {
      if (request.current()) {
        loadProblem = catalogError(error, 'Impossibile caricare i manuali della campagna.');
      }
    } finally {
      if (request.current()) loading = false;
    }
  }

  async function showPreview() {
    if (busy || loading || loadProblem || !changed || !lock) return;
    const request = updates.begin();
    busy = 'preview';
    problem = '';
    notice = '';
    preview = undefined;
    try {
      const result = await previewLock(campaignId, selected, request.signal);
      if (!request.current()) return;
      if (!sameSelection(result.baseReleaseIds, lock.releaseIds)) {
        problem = 'I manuali attivi sono cambiati. Ricontrolla la selezione e aggiorna l’anteprima.';
        refresh += 1;
        return;
      }
      preview = result;
      await tick();
      if (request.current()) previewTitle?.focus();
    } catch (error) {
      if (request.current()) problem = catalogError(error, 'Impossibile confrontare le release.');
    } finally {
      if (request.current()) busy = undefined;
    }
  }

  async function dismissPreview() {
    preview = undefined;
    await tick();
    previewButton?.focus();
  }

  async function apply() {
    if (busy || loading || loadProblem || !preview || !changed) return;
    const request = updates.begin();
    const confirmed = preview;
    busy = 'save';
    problem = '';
    try {
      const result = await saveLock(campaignId, selected, confirmed.baseReleaseIds, request.signal);
      if (!request.current()) return;
      lock = result;
      selected = result.releaseIds;
      const characters = new Map<string, string>();
      for (const reference of confirmed.affected) {
        if (reference.characterId) characters.set(reference.characterId, reference.characterName ?? reference.consumer);
      }
      affectedCharacters = [...characters];
      preview = undefined;
      notice = 'Manuali della campagna aggiornati.';
      onUpdated();
      await tick();
      if (request.current()) successMessage?.focus();
    } catch (error) {
      if (!request.current()) return;
      if (error instanceof ApiError && error.code === 'catalog_lock_changed') {
        preview = undefined;
        problem = 'I manuali attivi sono cambiati. Ricontrolla la selezione e aggiorna l’anteprima.';
        refresh += 1;
      } else {
        problem = catalogError(error, 'Impossibile salvare i manuali della campagna.');
      }
    } finally {
      if (request.current()) busy = undefined;
    }
  }

  $effect(() => {
    const id = campaignId;
    void revision;
    void refresh;
    void load(id);
    return loads.cancel;
  });
  $effect(() => () => updates.cancel());
</script>

<section class="catalog-panel" aria-labelledby="campaign-manuals-heading" data-pwa-update-blocked={busy || changed ? '' : undefined}>
  <h3 id="campaign-manuals-heading" tabindex="-1">Manuali della campagna</h3>

  {#if loadProblem}
    <p class="shell-alert" role="alert">{loadProblem}</p>
    <div class="catalog-actions"><button type="button" class="shell-button" onclick={() => { refresh += 1; }}>Riprova</button></div>
  {:else if !lock}
    <p class="catalog-muted" role="status">Caricamento dei manuali…</p>
  {:else}
    <p class="catalog-muted">Regolamento {lock.ruleset} · {lock.releaseIds.length} {lock.releaseIds.length === 1 ? 'release attiva' : 'release attive'}</p>
    {#if lock.mechanicsConflicts?.length}
      <div class="catalog-stack">
        <p class="shell-alert" role="status">Le meccaniche sono sospese per la presenza di origini Homebrew nel namespace riservato.</p>
        {#if lock.mechanicsConflicts.some(conflict => conflict.kind === 'selected')}
          <p>Rimuovi dalla selezione le release contrassegnate come «namespace riservato».</p>
        {/if}
        {#if lock.mechanicsConflicts.some(conflict => conflict.kind === 'encounter')}
          <p>Chiudi la sessione per conservare l’incontro interessato nello storico.</p>
        {/if}
        {#if onOpenCharacter && reviewCharacters.length}
          <ul class="catalog-list" aria-label="Schede da verificare">
            {#each reviewCharacters as [id, name] (id)}
              <li><button type="button" class="shell-button" onclick={() => onOpenCharacter?.(id)}>Apri scheda di {name}</button></li>
            {/each}
          </ul>
        {/if}
      </div>
    {/if}
    {#if groups.length}
      <p class="catalog-muted">Scegli una release per pacchetto. Il Manuale del Giocatore 2024 esclude l’edizione 2014. I supplementi 2014 compatibili restano disponibili.</p>
      <ul class="catalog-list">
        {#each groups as [packId, releases] (packId)}
          {@const active = releases.find(release => lock?.releaseIds.includes(release.id))}
          {@const candidate = releases.find(release => selected.includes(release.id))}
          {@const pickerId = `catalog-lock-${campaignId}-${packId}`}
          <li class="catalog-lock-row">
            <div class="shell-field">
              <label for={pickerId}>{(candidate ?? active ?? releases[0]).name}</label>
              <select id={pickerId} value={candidate?.id ?? ''} disabled={loading || busy !== undefined} onchange={event => changeRelease(releases, event.currentTarget.value)}>
                <option value="">Disattivato</option>
                {#each releases as release (release.id)}
                  <option value={release.id} disabled={release.selectable === false}>
                    {release.version}{release.id === active?.id ? ' · attiva' : ''}{release.selectable === false ? ' · namespace riservato' : ''}
                  </option>
                {/each}
              </select>
            </div>
            <div class="catalog-stack">
              {#if candidate}
                <p class="catalog-muted">
                  {candidate.sources.map(source => source.edition === 'system' ? source.name : `${source.name} (${source.edition})`).join(' · ')}
                </p>
                {#if candidate.dependencies.length}
                  <p class="catalog-muted">
                    Richiede {candidate.dependencies.map(id => {
                      const dependency = lock?.available.find(release => release.id === id);
                      return dependency ? `${dependency.name} ${dependency.version}` : id;
                    }).join(' · ')}
                  </p>
                {/if}
              {:else}
                <p class="catalog-muted"><code>{packId}</code></p>
              {/if}
            </div>
          </li>
        {/each}
      </ul>
      {#if problem}<p class="shell-alert" role="alert">{problem}</p>{/if}
      {#if notice}<p class="catalog-positive" role="status" tabindex="-1" bind:this={successMessage}>{notice}</p>{/if}
      {#if affectedCharacters.length && onOpenCharacter}
        <h4>Schede da confrontare</h4>
        <ul class="catalog-list">
          {#each affectedCharacters as [id, name] (id)}
            <li><button type="button" class="shell-button shell-plain" onclick={() => onOpenCharacter?.(id)}>Apri scheda · {name}</button></li>
          {/each}
        </ul>
      {/if}
      <div class="catalog-actions">
        <button type="button" class="shell-button" class:shell-primary={!preview} bind:this={previewButton}
          disabled={!changed || loading || busy !== undefined} onclick={showPreview}>
          {busy === 'preview' ? 'Confronto in corso…' : 'Anteprima modifiche'}
        </button>
      </div>
    {:else}
      <p class="catalog-muted">Nessun pacchetto disponibile. L’Owner può importarli dall’area Manuali dell’istanza.</p>
    {/if}

    {#if preview}
      <section class="catalog-stack catalog-lock-preview" aria-labelledby="campaign-lock-diff">
        <h4 id="campaign-lock-diff" tabindex="-1" bind:this={previewTitle}>Modifiche alle voci</h4>
        {#each diffSections as {label, entries} (label)}
          <details>
            <summary>{label} · {entries.length}</summary>
            {#if entries.length}
              <ul class="catalog-list">
                {#each entries as entry (entry)}<li><code>{entry}</code></li>{/each}
              </ul>
            {:else}
              <p class="catalog-muted">Nessuna voce.</p>
            {/if}
          </details>
        {/each}
        <h4>Riferimenti interessati · {preview.affected.length}</h4>
        {#if preview.affected.length}
          <p class="catalog-muted">Le schede conservano la revisione già assegnata.</p>
          <ul class="catalog-list">
            {#each preview.affected as reference}
              <li class="catalog-stack">
                <strong>{reference.characterName ?? reference.consumer}</strong>
                <span class="catalog-muted"><code>{reference.entryId}</code> · Revisione {reference.revision}</span>
                <div class="catalog-actions">
                  <button class="shell-button shell-plain" type="button" onclick={event => onReference(reference, event.currentTarget)}>Apri revisione</button>
                </div>
              </li>
            {/each}
          </ul>
        {:else}
          <p class="catalog-muted">Nessun riferimento coinvolto.</p>
        {/if}
        <div class="catalog-actions">
          <button type="button" class="shell-button shell-primary" disabled={loading || busy !== undefined} onclick={apply}>
            {busy === 'save' ? 'Salvataggio…' : 'Conferma i manuali'}
          </button>
          <button type="button" class="shell-button" disabled={busy !== undefined} onclick={dismissPreview}>Annulla anteprima</button>
        </div>
      </section>
    {/if}
  {/if}
</section>

<style>
  .catalog-lock-row {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 14rem), 1fr));
    align-items: end;
    gap: .45rem .8rem;
  }

  .catalog-lock-preview {
    border-top: 1px solid var(--border);
    padding-top: .75rem;
  }
</style>
