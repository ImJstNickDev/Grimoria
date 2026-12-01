<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { campaignDate } from '../campaigns/api';
  import { latestRequest } from '../campaigns/view';
  import { catalogError, listInstalledReleases, readPack, submitPack } from './api';
  import type { InstalledRelease, Validation } from './api';
  import './catalog.css';

  const listRequests = latestRequest();
  const packRequests = latestRequest();

  let releases = $state<InstalledRelease[]>();
  let fileInput = $state<HTMLInputElement>();
  let file = $state<File>();
  let checkedBody = $state<string>();
  let report = $state<Validation>();
  let reportHeading = $state<HTMLHeadingElement>();
  let refreshing = $state(false);
  let pending = $state<'validate' | 'install'>();
  let listProblem = $state('');
  let problem = $state('');
  let installed = $state('');

  async function loadReleases() {
    const request = listRequests.begin();
    refreshing = true;
    listProblem = '';
    try {
      const result = await listInstalledReleases(request.signal);
      if (request.current()) releases = result.releases;
    } catch (error) {
      if (request.current()) listProblem = catalogError(error, 'Impossibile caricare le release.');
    } finally {
      if (request.current()) refreshing = false;
    }
  }

  function selectPack() {
    file = fileInput?.files?.[0];
    report = undefined;
    checkedBody = undefined;
    problem = '';
    installed = '';
  }

  async function processPack(operation: 'validate' | 'install') {
    if (!file || pending || (operation === 'install' && checkedBody === undefined)) return;
    const request = packRequests.begin();
    const candidate = file;
    pending = operation;
    problem = '';
    installed = '';
    report = undefined;
    try {
      const body = operation === 'install' ? checkedBody! : await readPack(candidate);
      if (!request.current()) return;
      const result = await submitPack(operation, body, request.signal);
      if (!request.current()) return;
      if ('valid' in result) {
        report = result;
        checkedBody = operation === 'validate' && result.valid && result.status === 'candidate' ? body : undefined;
        await tick();
        if (request.current()) reportHeading?.focus();
      } else {
        checkedBody = undefined;
        if (fileInput) fileInput.value = '';
        file = undefined;
        installed = `Release ${result.packId} ${result.version} installata.`;
        void loadReleases();
      }
    } catch (error) {
      if (request.current()) {
        problem = catalogError(error, operation === 'validate'
          ? 'Impossibile verificare il pacchetto.' : 'Impossibile installare il pacchetto.');
      }
    } finally {
      if (request.current()) pending = undefined;
    }
  }

  onMount(() => {
    void loadReleases();
    return () => {
      listRequests.cancel();
      packRequests.cancel();
    };
  });

  const count = (amount: number, singular: string, plural: string) =>
    `${amount} ${amount === 1 ? singular : plural}`;

  const statusLabels = {
    installed: 'Installata', referenced: 'Referenziata', candidate: 'Candidata', invalid: 'Pacchetto non valido',
  };
</script>

<div class="catalog admin-catalog" data-pwa-update-blocked={file || pending ? '' : undefined}>
  <section class="catalog-panel" aria-labelledby="admin-catalog-upload">
    <h2 id="admin-catalog-upload">Importa un pacchetto</h2>
    <p class="catalog-muted">Verifica il pacchetto per vedere eventuali errori prima dell’installazione.</p>
    <form class="catalog-stack" onsubmit={(event) => { event.preventDefault(); void processPack('validate'); }}>
      <label class="shell-field catalog-file">
        Pacchetto JSON o ZIP
        <input bind:this={fileInput} type="file" accept=".json,.zip,application/json,application/zip"
          onchange={selectPack} disabled={pending !== undefined} required />
      </label>
      <div class="catalog-actions">
        <button type="submit" class="shell-button" class:shell-primary={checkedBody === undefined} disabled={!file || pending !== undefined}>
          {pending === 'validate' ? 'Verifica in corso…' : 'Verifica pacchetto'}
        </button>
      </div>
    </form>
    {#if problem}<p class="shell-alert" role="alert">{problem}</p>{/if}
    {#if installed}<p class="catalog-positive" role="status">{installed}</p>{/if}
    {#if report}
      <section class="catalog-stack pack-report" aria-labelledby="admin-pack-report">
        <h3 id="admin-pack-report" tabindex="-1" bind:this={reportHeading}>
          {statusLabels[report.status]}
        </h3>
        {#if report.name || report.packId}
          <p>
            <strong>{report.name ?? report.packId}</strong>
            {#if report.version} · {report.version}{/if}
            {#if report.entryCount !== undefined} · {count(report.entryCount, 'voce', 'voci')}{/if}
          </p>
        {/if}
        {#if report.errors.length}
          <ol class="catalog-list" aria-label="Diagnostica del pacchetto">
            {#each report.errors as issue}
              <li class="catalog-stack">
                <strong>{issue.message}</strong>
                <span class="catalog-muted">{issue.file} <code>{issue.path || '/'}</code> · {issue.code}</span>
              </li>
            {/each}
          </ol>
        {:else if report.status === 'installed'}
          <p class="catalog-muted">Questa release è già disponibile nell’istanza.</p>
        {/if}
      </section>
    {/if}
    {#if checkedBody !== undefined}
      <div class="catalog-actions">
        <button type="button" class="shell-button shell-primary" disabled={pending !== undefined} onclick={() => processPack('install')}>
          {pending === 'install' ? 'Installazione in corso…' : 'Installa release'}
        </button>
      </div>
    {/if}
  </section>

  <section class="catalog-stack" aria-labelledby="admin-catalog-releases">
    <div class="catalog-row">
      <h2 id="admin-catalog-releases">Release installate</h2>
      <button type="button" class="shell-button shell-plain" disabled={refreshing} onclick={loadReleases}>
        {refreshing ? 'Caricamento…' : 'Aggiorna elenco'}
      </button>
    </div>
    {#if listProblem}
      <p class="shell-alert" role="alert">{listProblem}</p>
    {:else if releases?.length === 0}
      <p class="catalog-muted">Nessun pacchetto installato.</p>
    {/if}
    {#if releases?.length}
      <ul class="catalog-list">
        {#each releases as release (release.releaseId)}
          <li class="catalog-stack">
            <div class="catalog-row">
              <strong>{release.name} · {release.version}</strong>
              <span class="catalog-muted" class:referenced={release.status === 'referenced'}>{statusLabels[release.status]}</span>
            </div>
            <p class="catalog-muted">
              <code>{release.packId}</code> · {count(release.entryCount, 'voce', 'voci')} · {count(release.campaignCount, 'campagna', 'campagne')} · {count(release.referenceCount, 'riferimento', 'riferimenti')}
            </p>
            <p class="catalog-muted">Data di installazione <time datetime={release.installedAt}>{campaignDate.format(new Date(release.installedAt))}</time></p>
          </li>
        {/each}
      </ul>
    {/if}
  </section>
</div>

<style>
  .admin-catalog h2 {
    font: clamp(1.7rem, 3.2vw, 2.25rem)/1.07 var(--heading);
  }

  .pack-report {
    border-top: 1px solid var(--border);
    padding-top: .75rem;
  }

  .catalog-muted.referenced {
    color: var(--gold);
  }

  @media (min-width: 52rem) {
    .admin-catalog {
      grid-template-columns: minmax(0, .9fr) minmax(0, 1.1fr);
      align-items: start;
    }
  }
</style>
