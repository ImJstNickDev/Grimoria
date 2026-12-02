<script lang="ts">
  import { onMount, tick } from 'svelte';
  import Shell from './Shell.svelte';
  import { getInstallContext } from './install-context';
  import { createNetworkMonitor } from './network-monitor';
  import PwaUpdateNotice from './PwaUpdateNotice.svelte';
  import { pwaAsset } from './pwa-update';
  import ThemeChoice from './settings/ThemeChoice.svelte';
  import { checkServer, type ServerCheck } from './status-client';
  import Icon from './ui/Icon.svelte';

  interface InstallPrompt extends Event {
    prompt(): Promise<unknown>;
  }

  let serverCheck = $state<ServerCheck>();
  let checking = $state(false);
  let browserOffline = $state(false);
  let checkedAt = $state<Date>();
  let installPrompt = $state<InstallPrompt>();
  let promptingInstall = $state(false);
  let installed = $state(false);
  let standalone = $state(false);
  let installationHelp = $state(false);
  let offlineReady = $state(false);
  let platform = $state(false);
  let showStatus = $state(false);
  let shellTitle = $state('');
  let builderFocused = $state(false);
  let campaignActive = $state(false);
  let authenticated = $state(false);
  let statusHeading = $state<HTMLHeadingElement>();
  let statusTrigger: HTMLButtonElement | undefined;

  const timeFormatter = new Intl.DateTimeFormat('it-IT', { timeStyle: 'medium' });
  const installContext = getInstallContext(navigator);
  const isStudio = installContext === 'studio';
  const canOfferInstallation = $derived(!isStudio && !standalone && !installed);
  const showManualInstall = $derived(canOfferInstallation && !installPrompt && installContext !== 'browser');

  function describe(result: ServerCheck | undefined, offline: boolean) {
    if (offline) {
      return { label: 'Dispositivo offline', detail: 'Ricollegati alla rete per verificare il server.', tone: 'issue' };
    }

    switch (result?.kind) {
      case 'ready':
        return { label: 'Server raggiungibile', tone: 'ready' };
      case 'http-error':
        return { label: 'Errore del server', detail: `Il controllo ha ricevuto una risposta HTTP ${result.statusCode}.`, tone: 'issue' };
      case 'unsupported-version':
        return { label: 'Protocollo incompatibile', detail: `Il server usa il protocollo ${result.version}, incompatibile con questa versione di Grimoria.`, tone: 'issue' };
      case 'redirect':
        return { label: 'Richiesta reindirizzata', detail: 'Il controllo di stato ha ricevuto un reindirizzamento. Verifica l’indirizzo dell’istanza e la configurazione del proxy per l’API.', tone: 'issue' };
      case 'invalid-response':
        return { label: 'Risposta non valida', detail: 'La risposta ricevuta non rispetta il protocollo di Grimoria.', tone: 'issue' };
      case 'timeout':
        return { label: 'Tempo scaduto', detail: 'Il server non ha risposto entro il limite della verifica.', tone: 'issue' };
      case 'unreachable':
        return { label: 'Server irraggiungibile', detail: 'Controlla la rete e la disponibilità del server. La verifica ripartirà automaticamente.', tone: 'issue' };
      default:
        return { label: 'Connessione in verifica', detail: 'Attendiamo la risposta del server.', tone: 'checking' };
    }
  }

  const connection = $derived(describe(serverCheck, browserOffline));
  const release = $derived(serverCheck?.kind === 'ready' ? serverCheck.status.release : undefined);
  const incompatible = $derived(serverCheck?.kind === 'unsupported-version' ? serverCheck : undefined);
  const correlationId = $derived(
    serverCheck?.kind === 'ready' ? serverCheck.status.correlationId
      : serverCheck?.kind === 'http-error' ? serverCheck.correlationId : incompatible?.correlationId,
  );

  const monitor = createNetworkMonitor({
    check: (signal) => checkServer(undefined, undefined, signal),
    onChange: (state) => {
      browserOffline = state.browserOffline;
      checking = state.checking;
      serverCheck = state.serverCheck;
      checkedAt = state.checkedAt;
    },
  });

  async function install() {
    const prompt = installPrompt;
    if (!prompt || promptingInstall) return;

    promptingInstall = true;
    try {
      await prompt.prompt();
    } catch {
      // The browser may withdraw the prompt before it opens.
    } finally {
      if (installPrompt === prompt) installPrompt = undefined;
      promptingInstall = false;
    }
  }

  function handleInstallAction() {
    if (installPrompt) void install();
    else installationHelp = !installationHelp;
  }

  async function openStatus(trigger: HTMLButtonElement) {
    statusTrigger = trigger;
    showStatus = true;
    await tick();
    statusHeading?.focus();
  }

  async function closeStatus() {
    showStatus = false;
    await tick();
    statusTrigger?.focus();
    statusTrigger = undefined;
  }

  onMount(() => {
    const displayMode = window.matchMedia('(display-mode: standalone)');

    function updateDisplayMode() {
      standalone = displayMode.matches || (navigator as Navigator & { standalone?: boolean }).standalone === true;
    }

    function captureInstall(event: Event) {
      const prompt = event as InstallPrompt;
      if (!canOfferInstallation || typeof prompt.prompt !== 'function') return;

      event.preventDefault();
      installPrompt = prompt;
    }

    function finishInstall() {
      installPrompt = undefined;
      installed = true;
      installationHelp = false;
    }

    function resumeChecks() {
      if (!document.hidden) void monitor.refresh();
    }

    function updateNetwork() {
      monitor.setOnline(navigator.onLine);
    }

    updateDisplayMode();
    displayMode.addEventListener('change', updateDisplayMode);
    window.addEventListener('beforeinstallprompt', captureInstall);
    window.addEventListener('appinstalled', finishInstall);
    window.addEventListener('online', updateNetwork);
    window.addEventListener('offline', updateNetwork);
    document.addEventListener('visibilitychange', resumeChecks);

    const timer = setInterval(resumeChecks, 8_000);
    updateNetwork();
    void monitor.refresh();

    return () => {
      monitor.stop();
      clearInterval(timer);
      displayMode.removeEventListener('change', updateDisplayMode);
      window.removeEventListener('beforeinstallprompt', captureInstall);
      window.removeEventListener('appinstalled', finishInstall);
      window.removeEventListener('online', updateNetwork);
      window.removeEventListener('offline', updateNetwork);
      document.removeEventListener('visibilitychange', resumeChecks);
    };
  });
</script>

<svelte:head>
  <title>{showStatus || (!platform && (browserOffline || serverCheck))
    ? 'Grimoria · Stato del server'
    : shellTitle ? 'Grimoria · ' + shellTitle : 'Grimoria'}</title>
</svelte:head>

{#if showStatus || (!builderFocused && !campaignActive)}
<header class="masthead">
  <div class="masthead-inner">
    <div class="brand">
      <img src={pwaAsset('/icons/grimoria-192.png')} width="46" height="46" alt="" />
      <span>Grimoria</span>
    </div>
    <div class="masthead-actions">
      {#if !authenticated}<ThemeChoice inMasthead />{/if}
      {#if platform}
        <button class="status-tool" type="button" onclick={(event) => showStatus ? closeStatus() : openStatus(event.currentTarget)}
          aria-expanded={showStatus} aria-controls="server-status" title={showStatus ? 'Torna a Grimoria' : 'Stato del server'}>
          <Icon name={showStatus ? 'arrow-left' : 'activity'} />
          <span>{showStatus ? 'Torna a Grimoria' : 'Stato del server'}</span>
        </button>
      {/if}
      {#if canOfferInstallation && (installPrompt || showManualInstall)}
        <button class="install" type="button" onclick={handleInstallAction}
          aria-disabled={promptingInstall} aria-expanded={installPrompt ? undefined : installationHelp}
          aria-controls={installPrompt ? undefined : 'install-help'}>
          <Icon name="download" size={18} />
          {installPrompt ? 'Installa app' : 'Come installare'}
        </button>
      {/if}
    </div>
  </div>
</header>
{/if}

<div class="workspace-update">
  <PwaUpdateNotice bind:offlineReady />
</div>

{#snippet installationInstructions()}
  <section id="install-help" class="install-help" hidden={!installationHelp} aria-labelledby="install-title">
    <h2 id="install-title">Aggiungere Grimoria al dispositivo</h2>
    {#if installContext === 'home-screen'}
      <p>Se vuoi aggiungere Grimoria alla schermata Home, apri <strong>Condividi</strong> e scegli <strong>Aggiungi alla schermata Home</strong>. Se disponibile, attiva <strong>Apri come app web</strong>.</p>
    {:else if installContext === 'safari-dock'}
      <p>Se vuoi aggiungere Grimoria al Dock, apri <strong>Condividi</strong> e scegli <strong>Aggiungi al Dock</strong> se l’opzione è disponibile.</p>
    {:else if installContext === 'firefox-android'}
      <p>Se vuoi aggiungere Grimoria alla schermata Home, apri il menu di Firefox e scegli <strong>Installa</strong> se l’opzione è disponibile.</p>
    {/if}
    {#if !window.isSecureContext}
      <p>Per riaprire la schermata offline, accedi all’istanza con un indirizzo HTTPS attendibile.</p>
    {/if}
  </section>
{/snippet}

{#if showManualInstall && platform && !showStatus && !builderFocused && !campaignActive}
  <div class="workspace-install-help">
    {@render installationInstructions()}
  </div>
{/if}

{#if platform && !showStatus}
  <div class="workspace-connection" role="status">
    {#if connection.tone === 'issue'}
      <div class="shell-alert">
        <strong>{connection.label}</strong>
        {#if connection.detail}<span>{connection.detail}</span>{/if}
      </div>
    {/if}
  </div>
{/if}

<Shell checkedAt={serverCheck?.kind === 'ready' ? checkedAt : undefined}
  hidden={showStatus} onAvailability={(available) => platform = available} onShowStatus={openStatus}
  bind:contextTitle={shellTitle} bind:builderFocused bind:campaignActive bind:authenticated />

<main id="server-status" hidden={platform && !showStatus}>
  {#if showManualInstall && (!platform || showStatus)}
    {@render installationInstructions()}
  {/if}
  <section class="status-card" aria-labelledby="page-title">
    <div class="intro">
      <h1 id="page-title" tabindex="-1" bind:this={statusHeading}>Stato del server</h1>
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
      <button class="retry" class:checking onclick={monitor.refresh} aria-disabled={checking || browserOffline}>
        <Icon name="refresh-cw" size={18} />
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

  <details class="technical">
    <summary>Dettagli della risposta</summary>
    {#if release || correlationId || incompatible}
      <dl>
        {#if serverCheck?.kind === 'ready'}
          <div><dt>Protocollo</dt><dd>{serverCheck.status.protocolVersion}</dd></div>
        {:else if incompatible}
          <div><dt>Protocollo ricevuto</dt><dd>{incompatible.version}</dd></div>
          {#if incompatible.statusCode}
            <div><dt>Stato HTTP</dt><dd>{incompatible.statusCode}</dd></div>
          {/if}
        {/if}
        {#if release}
          <div><dt>Revisione</dt><dd><code id="server-revision">{release.revision}</code></dd></div>
        {/if}
        {#if correlationId}
          <div><dt>ID richiesta</dt><dd><code>{correlationId}</code></dd></div>
        {/if}
      </dl>
    {:else}
      <p class="technical-empty">Nessun dettaglio disponibile per la verifica corrente.</p>
    {/if}
  </details>

  {#if offlineReady && !isStudio}
    <p class="offline-info">Puoi riaprire questa schermata anche senza connessione.</p>
  {/if}
</main>
