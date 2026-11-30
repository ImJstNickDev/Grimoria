<script lang="ts">
  import { onMount } from 'svelte';
  import { checkServer, type ServerCheck } from './status-client';

  interface InstallPrompt extends Event {
    prompt(): Promise<{ outcome: 'accepted' | 'dismissed' }>;
  }

  let serverCheck = $state<ServerCheck>();
  let checking = $state(false);
  let browserOffline = $state(false);
  let checkedAt = $state<Date>();
  let installPrompt = $state<InstallPrompt>();
  let installed = $state(false);
  let installationHelp = $state(false);
  let offlineReady = $state(false);
  let stopped = false;

  const timeFormatter = new Intl.DateTimeFormat('it-IT', { timeStyle: 'medium' });

  function describe(result: ServerCheck | undefined, offline: boolean) {
    switch (result?.kind) {
      case 'ready':
        return { label: 'Server raggiungibile', tone: 'ready' };
      case 'http-error':
        return { label: 'Errore del server', detail: `Il controllo ha ricevuto una risposta HTTP ${result.statusCode}.`, tone: 'issue' };
      case 'unsupported-version':
        return { label: 'Protocollo incompatibile', detail: `Il server usa il protocollo ${result.version}, incompatibile con questa versione di Grimoria.`, tone: 'issue' };
      case 'invalid-response':
        return { label: 'Risposta non valida', detail: 'La risposta ricevuta non rispetta il protocollo di Grimoria.', tone: 'issue' };
      case 'timeout':
        return { label: 'Tempo scaduto', detail: 'Il server non ha risposto entro il limite della verifica.', tone: 'issue' };
      case 'unreachable':
        return offline
          ? { label: 'Dispositivo offline', detail: 'Ricollegati alla rete per verificare il server.', tone: 'issue' }
          : { label: 'Server irraggiungibile', detail: 'Controlla la rete e la disponibilità del server. La verifica ripartirà automaticamente.', tone: 'issue' };
      default:
        return { label: 'Connessione in verifica', detail: 'Attendiamo la risposta del server.', tone: 'checking' };
    }
  }

  const connection = $derived(describe(serverCheck, browserOffline));
  const release = $derived(serverCheck?.kind === 'ready' ? serverCheck.status.release : undefined);
  const correlationId = $derived(
    serverCheck?.kind === 'ready' ? serverCheck.status.correlationId
      : serverCheck?.kind === 'http-error' ? serverCheck.correlationId : undefined,
  );

  async function refresh() {
    if (checking) return;

    checking = true;
    const result = await checkServer();

    if (stopped) return;

    browserOffline = !navigator.onLine;
    serverCheck = result;
    checkedAt = new Date();
    checking = false;
  }

  async function install() {
    if (installPrompt) {
      const prompt = installPrompt;
      installPrompt = undefined;

      try {
        const { outcome } = await prompt.prompt();
        installed = outcome === 'accepted';
        if (installed) return;
      } catch {
        // A browser can withdraw an installation prompt before it opens.
      }
    }

    installationHelp = !installationHelp;
  }

  onMount(() => {
    const standalone = window.matchMedia('(display-mode: standalone)');
    installed = standalone.matches || (navigator as Navigator & { standalone?: boolean }).standalone === true;
    browserOffline = !navigator.onLine;

    function captureInstall(event: Event) {
      event.preventDefault();
      installPrompt = event as InstallPrompt;
    }

    function finishInstall() {
      installPrompt = undefined;
      installed = true;
      installationHelp = false;
    }

    function resumeChecks() {
      if (!document.hidden) void refresh();
    }

    function updateNetwork() {
      browserOffline = !navigator.onLine;
      resumeChecks();
    }

    function updateWorkerState() {
      offlineReady = navigator.serviceWorker.controller !== null;
    }

    window.addEventListener('beforeinstallprompt', captureInstall);
    window.addEventListener('appinstalled', finishInstall);
    window.addEventListener('online', updateNetwork);
    window.addEventListener('offline', updateNetwork);
    document.addEventListener('visibilitychange', resumeChecks);

    if (import.meta.env.PROD && 'serviceWorker' in navigator) {
      updateWorkerState();
      navigator.serviceWorker.addEventListener('controllerchange', updateWorkerState);
      void navigator.serviceWorker.register('/sw.js').catch(() => {
        offlineReady = false;
      });
    }

    const timer = setInterval(resumeChecks, 8_000);
    void refresh();

    return () => {
      stopped = true;
      clearInterval(timer);
      window.removeEventListener('beforeinstallprompt', captureInstall);
      window.removeEventListener('appinstalled', finishInstall);
      window.removeEventListener('online', updateNetwork);
      window.removeEventListener('offline', updateNetwork);
      document.removeEventListener('visibilitychange', resumeChecks);
      navigator.serviceWorker?.removeEventListener('controllerchange', updateWorkerState);
    };
  });
</script>

<header class="masthead">
  <div class="brand">
    <img src="/icons/grimoria-192.png" width="38" height="38" alt="" />
    <span>Grimoria</span>
  </div>
  {#if !installed}
    <button class="install" onclick={install} aria-expanded={installationHelp} aria-controls="install-help">
      <span class="download-icon" aria-hidden="true"></span>
      Installa app
    </button>
  {/if}
</header>

<main>
  <section id="install-help" class="install-help" hidden={!installationHelp || installed} aria-labelledby="install-title">
    <h2 id="install-title">Aggiungi Grimoria al dispositivo</h2>
    <p>Su iPad, apri Grimoria in Safari e seleziona <strong>Condividi</strong> e <strong>Aggiungi alla schermata Home</strong>.</p>
    <p>Su Android o computer, cerca <strong>Installa app</strong> nel menu del browser.</p>
    {#if !offlineReady}
      <p>Per installare l’app e riaprire la schermata offline, usa un indirizzo HTTPS attendibile.</p>
    {/if}
  </section>

  <section class="status-card" aria-labelledby="page-title">
    <div class="intro">
      <h1 id="page-title">Stato del server</h1>
    </div>

    <div class="ornament" aria-hidden="true">
      <div class="orbit orbit-outer"></div>
      <div class="orbit orbit-inner"></div>
      <div class="orbit orbit-vertical"></div>
      <img src="/icons/grimoria-512.png" alt="" width="216" height="216" />
    </div>

    <div class="result">
      <div class="message" aria-live="polite">
        <p class="result-label" class:ready={connection.tone === 'ready'} class:issue={connection.tone === 'issue'}>
          <span class="status-dot" aria-hidden="true"></span>
          {connection.label}
        </p>
        {#if connection.detail}
          <p class="result-detail">{connection.detail}</p>
        {/if}
      </div>
      <button class="retry" onclick={refresh} aria-disabled={checking}>
        <span class="refresh-icon" aria-hidden="true">↻</span>
        {checking ? 'Verifica in corso' : 'Verifica ora'}
      </button>
    </div>

    <dl class="facts">
      <div>
        <dt>Istanza</dt>
        <dd>{window.location.host}</dd>
      </div>
      <div>
        <dt>Versione server</dt>
        <dd id="server-version">{release ? release.version : '—'}</dd>
      </div>
      <div>
        <dt>Ultima verifica</dt>
        <dd>
          {#if checkedAt}
            <time datetime={checkedAt.toISOString()}>{timeFormatter.format(checkedAt)}</time>
          {:else}
            —
          {/if}
        </dd>
      </div>
    </dl>
  </section>

  {#if release || correlationId}
    <details class="technical">
      <summary>Dettagli della risposta</summary>
      <dl>
        {#if serverCheck?.kind === 'ready'}
          <div><dt>Protocollo</dt><dd>{serverCheck.status.protocolVersion}</dd></div>
        {/if}
        {#if release}
          <div><dt>Revisione</dt><dd><code id="server-revision">{release.revision}</code></dd></div>
        {/if}
        {#if correlationId}
          <div><dt>ID richiesta</dt><dd><code>{correlationId}</code></dd></div>
        {/if}
      </dl>
    </details>
  {/if}

  {#if offlineReady}
    <p class="offline-info">Puoi riaprire questa schermata anche senza connessione.</p>
  {/if}
</main>
