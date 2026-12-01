<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { latestRequest } from '../campaigns/view';
  import { ApiError } from '../ui/api';
  import { catalogError, submitPack } from './api';
  import type { Diagnostic, Validation } from './api';
  import { createPackBatch, isPackFile, maxBatchFiles, packFileAccept, readPack, readStoredPackBatch, runPackBatch, storePackBatch } from './pack-import';
  import type { BatchFileReport, BatchPointer, BatchProgress, BatchReport, PackBatch } from './pack-import';

  let { onInstalled }: { onInstalled: () => void } = $props();
  const requests = latestRequest();
  const number = new Intl.NumberFormat('it', { maximumFractionDigits: 1 });

  type Selection = { key: number; file: File };
  type UploadProgress = Extract<BatchProgress, { phase: 'upload' }>;
  type ActivationProgress = Extract<BatchProgress, { phase: 'activation' }>;
  type Operation = 'batch' | 'validate' | 'install';
  let nextKey = 0;
  let input = $state<HTMLInputElement>();
  let responseHeading = $state<HTMLElement>();
  let selection = $state<Selection[]>([]);
  let dragTarget = $state(false);
  let pending = $state<Operation>();
  let problem = $state<{ operation: Operation; message: string }>();
  let selectionProblem = $state('');
  let singleReport = $state<Validation>();
  let checkedBody = $state<string>();
  let installedSingle = $state('');
  let batchReport = $state<BatchReport>();
  let uploadProgress = $state<UploadProgress>();
  let activationProgress = $state<ActivationProgress>();
  let batch: PackBatch | undefined;
  let batchStaged = $state(false);
  const batchInstalled = $derived(batchReport?.status === 'installed' && batchReport.valid);
  const reports = $derived(new Map(batchReport?.files.map(report => [report.index, report])));
  const fileRows = $derived(selection.length
    ? selection.map((item, index) => ({
      key: item.key, index, name: item.file.name, size: item.file.size, report: reports.get(index),
    }))
    : batchReport?.files.map(report => ({
      key: report.index, index: report.index, name: `File ${report.index + 1}`, size: undefined, report,
    })) ?? []);
  const canRetry = $derived(problem?.operation === 'batch');

  const validationLabels = {
    installed: 'Installata', candidate: 'Candidata', invalid: 'Pacchetto non valido',
  };
  const diagnosticActions: Record<string, string> = {
    missing_dependency: 'Aggiungi l’archivio della versione richiesta oppure installa la dipendenza e riprova.',
    duplicate_release: 'Rimuovi una delle copie di questa release dalla selezione.',
    dependency_cycle: 'Correggi le dipendenze nei manifest e aggiungi di nuovo i file aggiornati.',
    blocked_dependency_cycle: 'Correggi il ciclo nel pacchetto da cui dipende questa release.',
    unresolved_reference: 'Controlla che l’archivio dichiari la dipendenza dalla versione che contiene la voce indicata.',
    missing_file: 'Aggiungi di nuovo i file richiesti e ripeti l’importazione.',
  };

  function readableBytes(bytes: number) {
    if (bytes >= 1048576) return `${number.format(bytes / 1048576)} MiB`;
    if (bytes >= 1024) return `${number.format(bytes / 1024)} KiB`;
    return `${number.format(bytes)} B`;
  }

  function rememberStagedBatch(pointer?: BatchPointer) {
    batchStaged = Boolean(pointer);
    storePackBatch(pointer);
  }

  function resetResults() {
    batch = undefined;
    rememberStagedBatch();
    batchReport = undefined;
    singleReport = undefined;
    checkedBody = undefined;
    installedSingle = '';
    uploadProgress = undefined;
    activationProgress = undefined;
    problem = undefined;
  }

  function addFiles(files: FileList | readonly File[]) {
    if (pending) return;
    const candidates = Array.from(files);
    const valid = candidates.filter(isPackFile);
    const rejected = candidates.filter(file => !isPackFile(file));
    selectionProblem = rejected.length
      ? `Scegli file JSON o ZIP. Formato non supportato per ${rejected.map(file => file.name).join(', ')}.`
      : '';
    if (!valid.length) return;
    const previous = batchInstalled ? [] : selection;
    if (previous.length + valid.length > maxBatchFiles) {
      selectionProblem = `Puoi importare fino a ${maxBatchFiles} file alla volta. Riduci la selezione e aggiungi i file rimanenti in un secondo passaggio.`;
      return;
    }
    selection = [...previous, ...valid.map(file => ({ key: nextKey++, file }))];
    resetResults();
  }

  async function removeFile(key: number, event: MouseEvent) {
    const focused = event.currentTarget instanceof HTMLElement && document.activeElement === event.currentTarget;
    const element = event.currentTarget instanceof HTMLElement ? event.currentTarget.closest('li') : null;
    const next = element?.nextElementSibling?.querySelector('button') ?? element?.previousElementSibling?.querySelector('button');
    selection = selection.filter(item => item.key !== key);
    selectionProblem = '';
    resetResults();
    if (focused) {
      await tick();
      (next ?? input)?.focus();
    }
  }

  function dragOver(event: DragEvent) {
    if (!event.dataTransfer?.types.includes('Files')) return;
    event.preventDefault();
    event.dataTransfer.dropEffect = pending ? 'none' : 'copy';
    dragTarget = !pending;
  }

  function dragLeave(event: DragEvent) {
    if (event.currentTarget instanceof HTMLElement && event.relatedTarget instanceof Node &&
      event.currentTarget.contains(event.relatedTarget)) return;
    dragTarget = false;
  }

  function dropFiles(event: DragEvent) {
    event.preventDefault();
    dragTarget = false;
    if (event.dataTransfer?.files.length) addFiles(event.dataTransfer.files);
  }

  async function focusResponse(current: () => boolean) {
    await tick();
    if (current()) responseHeading?.focus();
  }

  function recordProgress(progress: BatchProgress) {
    if (progress.phase === 'upload') uploadProgress = progress;
    if (progress.phase === 'activation') activationProgress = progress;
  }

  async function importBatch() {
    if (pending || (!selection.length && !batch) || batchInstalled) return;
    const request = requests.begin();
    pending = 'batch';
    dragTarget = false;
    batchReport = undefined;
    singleReport = undefined;
    checkedBody = undefined;
    problem = undefined;
    activationProgress = undefined;
    try {
      batch ??= createPackBatch(selection.map(item => item.file));
      const report = await runPackBatch(batch, request.signal, recordProgress, { onStaged: rememberStagedBatch });
      if (!request.current()) return;
      batchReport = report;
      batch = undefined;
      rememberStagedBatch();
      if (report.status === 'installed') onInstalled();
      else activationProgress = undefined;
      await focusResponse(request.current);
    } catch (error) {
      if (!request.current()) return;
      let message: string;
      if (error instanceof ApiError && [404, 410].includes(error.status)) {
        batch = undefined;
        rememberStagedBatch();
        message = selection.length
          ? 'L’importazione sul server non è più disponibile. Riprova per caricare di nuovo i file.'
          : 'L’importazione sul server non è più disponibile. Aggiungi di nuovo i file per riprovare.';
      } else if (error instanceof ApiError && error.status === 413 && !activationProgress && uploadProgress) {
        const name = selection[uploadProgress.received]?.file.name;
        message = `${name ? `${name} supera` : 'Un file supera'} la dimensione massima accettata. Rimuovi il file o scegli un archivio più piccolo.`;
      } else {
        message = catalogError(error, batchStaged
          ? 'Impossibile recuperare l’esito. Controlla la connessione e riprova per seguire la stessa importazione.'
          : 'Caricamento interrotto. Controlla la connessione e riprova con la stessa selezione.');
      }
      problem = { operation: 'batch', message };
      await focusResponse(request.current);
    } finally {
      if (request.current()) pending = undefined;
    }
  }

  async function processSingle(operation: 'validate' | 'install') {
    const file = selection[0]?.file;
    if (!file || selection.length !== 1 || pending || batchInstalled || (operation === 'install' && checkedBody === undefined)) return;
    const request = requests.begin();
    pending = operation;
    problem = undefined;
    singleReport = undefined;
    batchReport = undefined;
    uploadProgress = undefined;
    activationProgress = undefined;
    try {
      const body = operation === 'install' ? checkedBody! : await readPack(file);
      if (!request.current()) return;
      const result = await submitPack(operation, body, request.signal);
      if (!request.current()) return;
      if ('valid' in result) {
        singleReport = result;
        checkedBody = operation === 'validate' && result.valid && result.status === 'candidate' ? body : undefined;
      } else {
        selection = [];
        resetResults();
        installedSingle = `Release ${result.packId} ${result.version} installata.`;
        onInstalled();
      }
      await focusResponse(request.current);
    } catch (error) {
      if (request.current()) {
        const fallback = operation === 'validate' ? 'Impossibile verificare il pacchetto.' : 'Impossibile installare il pacchetto.';
        problem = { operation, message: catalogError(error, fallback) };
        await focusResponse(request.current);
      }
    } finally {
      if (request.current()) pending = undefined;
    }
  }

  function fileStatus(report: BatchFileReport) {
    if (!report.valid) return 'Da correggere';
    if (report.alreadyInstalled) return 'Già installata';
    return batchInstalled ? 'Attivata' : 'Verificata';
  }

  onMount(() => {
    batch = readStoredPackBatch();
    if (batch) void importBatch();
    return requests.cancel;
  });
</script>

{#snippet diagnostics(errors: Diagnostic[])}
  <ul class="diagnostics" aria-label="Diagnostica dell’importazione">
    {#each errors as issue}
      <li class="catalog-stack">
        <strong>{issue.message}</strong>
        {#if diagnosticActions[issue.code]}<span>{diagnosticActions[issue.code]}</span>{/if}
        <span class="catalog-muted">{issue.file} <code>{issue.path || '/'}</code> · {issue.code}</span>
      </li>
    {/each}
  </ul>
{/snippet}

<section class="catalog-panel" aria-labelledby="admin-catalog-upload" data-pwa-update-blocked={pending || batchStaged || (selection.length && !batchInstalled) ? '' : undefined}>
  <h2 id="admin-catalog-upload">Importa pacchetti</h2>
  <p class="catalog-muted">Aggiungi uno o più file. Le dipendenze devono essere incluse nella selezione o già installate.</p>

  <form class="catalog-stack" onsubmit={(event) => {
    event.preventDefault();
    if (checkedBody !== undefined) void processSingle('install');
    else void importBatch();
  }}>
    <div class="pack-drop" class:drag-target={dragTarget} data-pack-drop role="group" aria-label="Selezione dei file da importare"
      ondragover={dragOver} ondragleave={dragLeave} ondrop={dropFiles}>
      <label class="shell-button shell-plain picker-button">
        Scegli file
        <input bind:this={input} type="file" multiple accept={packFileAccept} aria-label="File JSON o ZIP"
          aria-describedby="admin-archive-instructions" disabled={pending !== undefined} onchange={(event) => {
            if (event.currentTarget.files) addFiles(event.currentTarget.files);
            event.currentTarget.value = '';
          }} />
      </label>
      <p class="catalog-muted" id="admin-archive-instructions">Oppure trascina qui i file JSON o ZIP.</p>
    </div>
    {#if selectionProblem}<p class="shell-alert" role="alert">{selectionProblem}</p>{/if}

    {#if batchReport}
      <section class="catalog-stack pack-report" aria-labelledby="admin-batch-report">
        <h3 id="admin-batch-report" tabindex="-1" bind:this={responseHeading}>
          {batchInstalled ? 'Importazione completata' : 'Importazione da correggere'}
        </h3>
        {#if batchInstalled}
          {@const already = batchReport.files.filter(file => file.alreadyInstalled).length}
          {@const added = batchReport.files.length - already}
          <p class="catalog-positive">
            {added === 1 ? 'Attivata' : 'Attivate'} {added} di {batchReport.files.length} release.
            {#if already === 1}Una release era già installata.
            {:else if already}{already} release erano già installate.{/if}
          </p>
        {:else}
          <p class="catalog-muted">Controlla i dettagli, aggiorna la selezione e riprova.</p>
        {/if}
        {#if batchReport.errors.length}{@render diagnostics(batchReport.errors)}{/if}
      </section>
    {/if}

    {#if fileRows.length}
      <ul class="catalog-list pack-files" aria-label={selection.length ? 'File selezionati' : 'Esiti dei file'}>
        {#each fileRows as item (item.key)}
          {@const report = item.report}
          <li class="catalog-stack">
            <div class="catalog-row">
              <strong>{item.name}</strong>
              {#if report}
                <span class:catalog-positive={batchInstalled}>{fileStatus(report)}</span>
              {:else if item.size !== undefined}
                <span class="catalog-muted">{readableBytes(item.size)}</span>
              {/if}
            </div>
            {#if report?.name || report?.packId}
              <p class="catalog-muted">
                {report.name ?? report.packId}{report.version ? ` · ${report.version}` : ''}
              </p>
            {/if}
            {#if report?.errors.length}{@render diagnostics(report.errors)}{/if}
            {#if !batchInstalled && selection.length}
              <button type="button" class="shell-button shell-plain remove-file" aria-label={`Rimuovi ${item.name}, file ${item.index + 1}`}
                disabled={pending !== undefined} onclick={(event) => removeFile(item.key, event)}>Rimuovi</button>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}

    {#if !batchInstalled}
      <div class="catalog-actions">
        <button type="submit" class="shell-button shell-primary" disabled={(!selection.length && !batchStaged) || pending !== undefined}>
          {#if pending === 'batch'}Importazione in corso…
          {:else if pending === 'install'}Installazione in corso…
          {:else if checkedBody !== undefined}Installa release
          {:else if canRetry || batchReport?.status === 'invalid'}Riprova l’importazione
          {:else}Importa e attiva{/if}
        </button>
        {#if selection.length === 1 && !batchStaged}
          <button type="button" class="shell-button shell-plain" disabled={pending !== undefined} onclick={() => processSingle('validate')}>
            {pending === 'validate' ? 'Verifica in corso…' : 'Verifica pacchetto'}
          </button>
        {/if}
      </div>
    {/if}
  </form>

  {#if uploadProgress}
    <div class="catalog-stack import-progress">
      <div class="catalog-stack">
        <label for="admin-pack-upload-progress">Upload dei file</label>
        <progress id="admin-pack-upload-progress" max={uploadProgress.total || 1}
          value={uploadProgress.total ? uploadProgress.loaded : uploadProgress.received === uploadProgress.fileCount ? 1 : 0}
          aria-describedby="admin-pack-upload-detail"></progress>
        <p id="admin-pack-upload-detail" class="catalog-muted">
          {readableBytes(uploadProgress.loaded)} di {readableBytes(uploadProgress.total)} · {uploadProgress.received} di {uploadProgress.fileCount} file ricevuti
        </p>
      </div>
      <div class="catalog-stack">
        <label for="admin-pack-activation-progress">Attivazione delle release</label>
        <progress id="admin-pack-activation-progress" max={(activationProgress?.total ?? uploadProgress.fileCount) + 1}
          value={(activationProgress?.completed ?? 0) + (activationProgress?.committed ? 1 : 0)}
          aria-describedby="admin-pack-activation-detail"></progress>
        <p id="admin-pack-activation-detail" class="catalog-muted">
          {#if activationProgress?.committed}
            {activationProgress.total} di {activationProgress.total} release disponibili.
          {:else if pending === 'batch' && activationProgress}
            {#if activationProgress.completed === 0}Verifica dei file e delle dipendenze in corso…
            {:else}
              {activationProgress.completed} di {activationProgress.total} release elaborate.
              {#if activationProgress.completed === activationProgress.total}Conferma in corso…{/if}
            {/if}
          {:else if pending === 'batch'}
            In attesa dell’upload.
          {:else if problem}
            Esito da verificare. Puoi riprendere la stessa importazione.
          {:else}
            Attivazione in attesa di una selezione valida.
          {/if}
        </p>
      </div>
    </div>
  {/if}

  {#if pending === 'batch'}
    <p class="visually-hidden" role="status">
      {activationProgress ? 'Verifica e attivazione delle release in corso.' : 'Upload dei file in corso.'}
    </p>
  {/if}
  {#if problem}<p class="shell-alert" role="alert" tabindex="-1" bind:this={responseHeading}>{problem.message}</p>{/if}
  {#if installedSingle}<p class="catalog-positive" role="status" tabindex="-1" bind:this={responseHeading}>{installedSingle}</p>{/if}
  {#if singleReport}
    <section class="catalog-stack pack-report" aria-labelledby="admin-pack-report">
      <h3 id="admin-pack-report" tabindex="-1" bind:this={responseHeading}>{validationLabels[singleReport.status]}</h3>
      {#if singleReport.name || singleReport.packId}
        <p>
          <strong>{singleReport.name ?? singleReport.packId}</strong>
          {#if singleReport.version} · {singleReport.version}{/if}
          {#if singleReport.entryCount !== undefined} · {singleReport.entryCount} {singleReport.entryCount === 1 ? 'voce' : 'voci'}{/if}
        </p>
      {/if}
      {#if singleReport.errors.length}
        {@render diagnostics(singleReport.errors)}
      {:else if singleReport.status === 'installed'}
        <p class="catalog-muted">Questa release è già disponibile nell’istanza.</p>
      {/if}
    </section>
  {/if}
</section>

<style>
  h2 {
    font: clamp(1.7rem, 3.2vw, 2.25rem)/1.07 var(--heading);
  }

  .pack-drop {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    justify-items: center;
    gap: .35rem;
    padding: .8rem;
    border: 1px dashed color-mix(in srgb, var(--gold) 48%, var(--border));
    border-radius: .35rem;
    text-align: center;
  }

  .pack-drop.drag-target {
    border-color: var(--gold);
    background: var(--raised);
  }

  .picker-button {
    position: relative;
    cursor: pointer;
  }

  .picker-button:has(input:focus-visible) {
    outline: 2px solid var(--gold);
    outline-offset: 3px;
  }

  .picker-button:has(input:disabled) {
    opacity: .55;
    cursor: default;
  }

  .picker-button input {
    position: absolute;
    width: 1px;
    height: 1px;
    padding: 0;
    clip-path: inset(50%);
  }

  .pack-files .catalog-row strong {
    min-width: 0;
  }

  .remove-file {
    justify-self: start;
  }

  .pack-report {
    border-top: 1px solid var(--border);
    padding-top: .75rem;
  }

  .import-progress > div {
    gap: .25rem;
  }

  progress {
    width: 100%;
    accent-color: var(--gold);
  }

  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
  }

  .diagnostics {
    display: grid;
    gap: .5rem;
    padding-inline-start: .65rem;
    border-inline-start: 1px solid var(--border);
    list-style: none;
  }
</style>
