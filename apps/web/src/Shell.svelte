<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { ApiError, api, errorMessage, sessionInvalidEvent } from './ui/api';
  import AccessForm from './auth/AccessForm.svelte';
  import Workspace from './auth/Workspace.svelte';
  import type { Account } from './auth/account';
  import { readInvite, type Invite } from './auth/invite-links';
  import './ui/shell.css';

  interface Props {
    checkedAt?: Date;
    hidden: boolean;
    onAvailability: (available: boolean) => void;
    onShowStatus: (trigger: HTMLButtonElement) => void;
    contextTitle: string;
    builderFocused?: boolean;
    campaignActive?: boolean;
    authenticated?: boolean;
  }

  let { checkedAt, hidden, onAvailability, onShowStatus, contextTitle = $bindable(), builderFocused = $bindable(false),
    campaignActive = $bindable(false), authenticated = $bindable(false) }: Props = $props();
  let active = $state(false);
  let required = $state<boolean>();
  let account = $state<Account>();
  let invite = $state<Invite>();
  let pending = $state(false);
  let checkingProfile = $state(false);
  let failure = $state('');
  let signingOut = $state(false);
  let logoutFailure = $state('');
  let workspaceTitle = $state('Campagne');
  let platformRequest: AbortController | undefined;
  let profileRequest: AbortController | undefined;
  let sessions: BroadcastChannel | undefined;

  async function checkPlatform() {
    if (pending) return;
    pending = true;
    failure = '';
    const request = new AbortController();
    platformRequest = request;
    const timeout = setTimeout(() => request.abort(), 4_000);

    try {
      const result = await api<{ required: boolean }>('/setup', { signal: request.signal });
      if (typeof result?.required !== 'boolean') return;
      required = result.required;
      active = true;
      onAvailability(true);
      if (!required) await checkAccount(true);
    } catch (error) {
      if (active) failure = errorMessage(error, 'Impossibile verificare lo stato dell’istanza.');
    } finally {
      clearTimeout(timeout);
      pending = false;
    }
  }

  $effect(() => {
    if (!checkedAt) return;
    untrack(() => {
      if (!active) void checkPlatform();
      else if (!document.hidden && account) void checkAccount();
    });
  });

  async function checkAccount(reset = false) {
    if (signingOut || !active || required || (!account && !reset)) return;
    profileRequest?.abort();
    const request = new AbortController();
    profileRequest = request;
    const timeout = setTimeout(() => request.abort(), 4_000);
    if (reset) {
      checkingProfile = true;
      account = undefined;
      failure = '';
    }

    try {
      const next = await api<Account>('/auth/me', { signal: request.signal });
      if (profileRequest === request) account = next;
    } catch (error) {
      if (profileRequest !== request) return;
      if (error instanceof ApiError && error.status === 401) {
        account = undefined;
      } else if (reset) {
        failure = errorMessage(error, 'Impossibile verificare l’accesso. Controlla la connessione.');
      }
    } finally {
      clearTimeout(timeout);
      if (profileRequest === request) {
        profileRequest = undefined;
        checkingProfile = false;
      }
    }
  }

  function signedIn(value: Account) {
    profileRequest?.abort();
    profileRequest = undefined;
    checkingProfile = false;
    required = false;
    if (invite?.kind === 'register') invite = undefined;
    account = value;
    sessions?.postMessage('changed');
  }

  async function signOut() {
    if (signingOut) return;
    profileRequest?.abort();
    profileRequest = undefined;
    signingOut = true;
    logoutFailure = '';
    try {
      await api('/auth/logout', { method: 'POST', body: {} });
      account = undefined;
      sessions?.postMessage('changed');
    } catch (error) {
      if (error instanceof ApiError && error.status === 401) {
        account = undefined;
        sessions?.postMessage('changed');
      } else {
        logoutFailure = errorMessage(error, 'Uscita non riuscita. Controlla la connessione e riprova.');
      }
    } finally {
      signingOut = false;
    }
  }

  onMount(() => {
    function receiveInvite() {
      const incoming = readInvite(window.location.hash);
      if (!incoming) return;
      invite = incoming;
      const cleanUrl = window.location.pathname + window.location.search;
      window.history.replaceState(window.history.state, '', cleanUrl);
    }

    function revalidate() {
      if (!document.hidden) void checkAccount();
    }

    function revalidateSession() {
      void checkAccount();
    }

    function restorePage(event: PageTransitionEvent) {
      if (event.persisted) void checkAccount(true);
    }

    receiveInvite();
    if (typeof BroadcastChannel !== 'undefined') {
      sessions = new BroadcastChannel('grimoria-session');
      sessions.onmessage = (event) => {
        if (event.data !== 'changed') return;
        if (required) void checkPlatform();
        else void checkAccount(true);
      };
    }
    window.addEventListener('hashchange', receiveInvite);
    window.addEventListener('focus', revalidate);
    window.addEventListener('online', revalidate);
    window.addEventListener('pageshow', restorePage);
    window.addEventListener(sessionInvalidEvent, revalidateSession);
    document.addEventListener('visibilitychange', revalidate);
    return () => {
      platformRequest?.abort();
      profileRequest?.abort();
      profileRequest = undefined;
      sessions?.close();
      sessions = undefined;
      window.removeEventListener('hashchange', receiveInvite);
      window.removeEventListener('focus', revalidate);
      window.removeEventListener('online', revalidate);
      window.removeEventListener('pageshow', restorePage);
      window.removeEventListener(sessionInvalidEvent, revalidateSession);
      document.removeEventListener('visibilitychange', revalidate);
    };
  });

  const mode = $derived(required ? 'setup' : invite?.kind === 'register' ? 'register' : 'login');
  const accessTitles = { setup: 'Configurazione iniziale', register: 'Registrazione', login: 'Accesso' };

  $effect(() => {
    authenticated = Boolean(account);
    contextTitle = !active ? '' : account ? workspaceTitle : accessTitles[mode];
  });
</script>

{#if active}
  <main class="game-shell" class:game-shell-campaign={campaignActive} {hidden}>
    {#if account}
      {#key account.id}
        <Workspace {account} {invite} {signingOut} {logoutFailure} bind:contextTitle={workspaceTitle} bind:builderFocused bind:campaignActive {onShowStatus}
          onSignOut={signOut} onAccountChange={() => checkAccount()} dismissInvite={() => invite = undefined} />
      {/key}
    {:else if pending || checkingProfile}
      <p class="shell-hint" role="status">Verifica dell’accesso in corso…</p>
    {:else if failure}
      <div class="shell-panel shell-message">
        <h1 class="shell-view-title">Accesso a Grimoria</h1>
        <p class="shell-alert" role="alert">{failure}</p>
        <button type="button" class="shell-button" onclick={checkPlatform}>Riprova</button>
      </div>
    {:else}
      {#key mode}
        <AccessForm {mode} invite={invite?.kind === 'register' ? invite.token : undefined}
          campaignInvite={invite?.kind === 'campaign'} onAccess={signedIn} onRefresh={checkPlatform}
          onCancel={mode === 'register' ? () => invite = undefined : undefined} />
      {/key}
    {/if}
  </main>
{/if}
