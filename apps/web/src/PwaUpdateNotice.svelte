<script lang="ts">
  import { onMount } from 'svelte';
  import { createPwaUpdates, getPwaShellName, type PwaUpdateState } from './pwa-update';

  let { offlineReady = $bindable(false) }: { offlineReady: boolean } = $props();
  let updateStatus = $state<PwaUpdateState>({ offlineReady: false, available: false, applying: false, failed: false });
  let blocked = $state(false);
  let updates: ReturnType<typeof createPwaUpdates> | undefined;
  const blockerAttribute = 'data-pwa-update-blocked';
  const isBlocked = () => document.querySelector(`[${blockerAttribute}]`) !== null;

  onMount(() => {
    const shell = getPwaShellName();
    if (!import.meta.env.PROD || !shell || !navigator.serviceWorker) return;

    updates = createPwaUpdates({
      serviceWorker: navigator.serviceWorker,
      shell,
      isBlocked,
      onChange(next) {
        updateStatus = next;
        offlineReady = updateStatus.offlineReady;
      },
      reload: () => window.location.reload(),
    });
    void updates.start();

    const syncBlockers = () => { blocked = isBlocked(); };
    const observer = new MutationObserver(syncBlockers);
    observer.observe(document.body, { childList: true, subtree: true, attributes: true, attributeFilter: [blockerAttribute] });
    syncBlockers();

    let lastCheck = Date.now();
    function maintain(force: boolean) {
      const check = navigator.onLine && (force || Date.now() - lastCheck >= 60_000);
      if (check) lastCheck = Date.now();
      updates?.maintain(check);
    }
    const foreground = () => { if (!document.hidden) maintain(false); };
    const reconnect = () => maintain(true);
    const interval = setInterval(foreground, 8_000);
    document.addEventListener('visibilitychange', foreground);
    window.addEventListener('online', reconnect);
    window.addEventListener('pageshow', foreground);

    return () => {
      observer.disconnect();
      clearInterval(interval);
      document.removeEventListener('visibilitychange', foreground);
      window.removeEventListener('online', reconnect);
      window.removeEventListener('pageshow', foreground);
      updates?.stop();
    };
  });
</script>

{#if updateStatus.available || updateStatus.applying}
  <section class="update-notice" aria-label="Aggiornamento di Grimoria">
    <div role="status">
      <strong>Aggiornamento disponibile</strong>
      {#if updateStatus.applying}
        <p>Applicazione in corso…</p>
      {:else if blocked}
        <p>Salva o annulla il lavoro in corso per aggiornare questa scheda.</p>
      {:else if updateStatus.failed}
        <p>L’aggiornamento non è riuscito. Riprova tra poco.</p>
      {/if}
    </div>
    <button onclick={() => updates?.apply()} disabled={blocked || updateStatus.applying}>Aggiorna questa scheda</button>
  </section>
{/if}

<style>
  .update-notice {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: .75rem 1rem;
    width: 100%;
    padding: .8rem 1rem;
    margin-block-end: 1rem;
    color: #f3edff;
    background: #262035;
    border: 1px solid #55436e;
    border-radius: .75rem;
  }

  p {
    margin: .25rem 0 0;
    color: #dacfe9;
    font-size: .9rem;
  }

  button {
    min-height: 2.75rem;
    padding: .5rem .85rem;
    border: 1px solid #bba8da;
    border-radius: .5rem;
    color: #1d1429;
    background: #d8c3f6;
    font: inherit;
    font-weight: 600;
    cursor: pointer;
  }

  button:disabled {
    opacity: .63;
    cursor: default;
  }
</style>
