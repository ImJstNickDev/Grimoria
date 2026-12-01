<script lang="ts">
  import { tick } from 'svelte';
  import { ApiError, api, errorMessage } from '../ui/api';
  import type { Account } from './account';
  import './access.css';

  interface Props {
    mode: 'login' | 'register' | 'setup';
    invite?: string;
    campaignInvite?: boolean;
    onAccess: (value: Account) => void;
    onCancel?: () => void;
    onRefresh: () => void;
  }

  let { mode, invite, campaignInvite = false, onAccess, onCancel, onRefresh }: Props = $props();
  let name = $state('');
  let username = $state('');
  let password = $state('');
  let setupToken = $state('');
  let passwordVisible = $state(false);
  let pending = $state(false);
  let failure = $state('');
  let failureMessage = $state<HTMLParagraphElement>();
  let credentialForm = $state<HTMLFormElement>();
  let tokenField = $state<HTMLInputElement>();
  const registering = $derived(mode !== 'login');
  const usernamePattern = String.raw`[A-Za-z0-9._\-]{3,64}`;

  // Keep the masked token outside the form that password managers capture.
  function submitFromToken(event: KeyboardEvent) {
    if (event.defaultPrevented || event.isComposing || event.key !== 'Enter') return;
    event.preventDefault();
    if (tokenField?.reportValidity()) credentialForm?.requestSubmit();
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (pending) return;
    if (mode === 'setup' && !tokenField?.reportValidity()) return;
    failure = '';
    if (registering) {
      const length = [...password].length;
      if (length < 12 || length > 128) {
        failure = 'Usa una password da 12 a 128 caratteri.';
      } else if (name.trim().length === 0 || [...name.trim()].length > 100) {
        failure = 'Inserisci un nome da 1 a 100 caratteri.';
      }
      if (failure) {
        await tick();
        failureMessage?.focus();
        return;
      }
    }
    pending = true;

    try {
      const body = registering
        ? { name: name.trim(), username: username.trim(), password, token: mode === 'setup' ? setupToken.trim() : invite }
        : { username: username.trim(), password };
      const path = mode === 'setup' ? '/setup' : `/auth/${mode}`;
      const account = await api<Account>(path, { method: 'POST', body });
      password = '';
      setupToken = '';
      onAccess(account);
    } catch (error) {
      if (error instanceof ApiError && error.status === 401) {
        failure = mode === 'setup' ? 'Il token di inizializzazione non è valido.' : 'Nome utente o password non validi.';
      } else if (error instanceof ApiError && error.status === 409) {
        failure = mode === 'setup'
          ? 'L’istanza è già stata inizializzata. Accedi con il tuo account.'
          : 'Questo nome utente è già in uso.';
        if (mode === 'setup') onRefresh();
      } else if (error instanceof ApiError && error.status === 400 && mode === 'register') {
        failure = 'L’invito potrebbe essere scaduto, revocato o esaurito. Verifica anche i dati inseriti.';
      } else {
        failure = errorMessage(error, 'Accesso non riuscito. Controlla la connessione e riprova.');
      }
      await tick();
      failureMessage?.focus();
    } finally {
      pending = false;
    }
  }
</script>

<section class="access-layout" aria-labelledby="access-title">
  <div class="access-form" class:access-form--registration={registering}
    data-pwa-update-blocked={pending || name || username || password || setupToken ? "" : undefined}>
    <header class="access-heading">
      <h1 id="access-title">
        {#if mode === 'setup'}Configura Grimoria
        {:else if mode === 'register'}Unisciti al gruppo
        {:else}Accedi a Grimoria{/if}
      </h1>
      <p>
        {#if mode === 'setup'}Crea il primo account Owner per gestire l’accesso all’istanza.
        {:else if mode === 'register'}Usa questo invito per creare il tuo account.
        {:else if campaignInvite}Accedi con il tuo account per accettare l’invito alla campagna.
        {:else}Ritrova le campagne del tuo gruppo.{/if}
      </p>
    </header>

    {#if mode === 'setup'}
      <label class="shell-field" for="setup-token">
        Token di inizializzazione
        <input id="setup-token" bind:this={tokenField} bind:value={setupToken} type="password"
          autocomplete="one-time-code" data-op-ignore spellcheck="false" required
          aria-describedby="setup-command" onkeydown={submitFromToken} />
      </label>
      <details class="setup-help" id="setup-command">
        <summary>Come ottenere il token</summary>
        <p>Esegui il comando dalla cartella del file Compose, sul server dell’istanza.</p>
        <code>docker compose exec grimoria grimoria-server setup-token</code>
      </details>
    {/if}

    <form id="access-credentials" class="access-credentials" method="post" bind:this={credentialForm}
      onsubmit={submit} aria-labelledby="access-title">
      {#if registering}
        <label class="shell-field" for="access-name">
          Nome e cognome
          <input id="access-name" name="name" bind:value={name} autocomplete="name" data-op-ignore required />
        </label>
      {/if}

      <label class="shell-field" for="access-username">
        Nome utente
        <input id="access-username" name="username" bind:value={username} autocomplete="username" autocapitalize="none" spellcheck="false"
          pattern={registering ? usernamePattern : undefined} maxlength="64" required
          aria-describedby={registering ? 'username-help' : undefined} />
        {#if registering}<span class="shell-hint" id="username-help">Da 3 a 64 caratteri. Usa lettere senza accenti, numeri, punti, trattini o underscore.</span>{/if}
      </label>

      <div class="shell-field">
        <label for="access-password">Password</label>
        <div class="access-password">
          <input id="access-password" name="password" bind:value={password} type={passwordVisible ? 'text' : 'password'}
            autocomplete={registering ? 'new-password' : 'current-password'}
            passwordrules={registering ? 'minlength: 12; maxlength: 128;' : undefined}
            required aria-describedby={registering ? 'password-help' : undefined} />
          <button class="access-password-toggle" type="button" aria-controls="access-password"
            aria-label="Mostra password" aria-pressed={passwordVisible}
            title={passwordVisible ? 'Nascondi password' : 'Mostra password'}
            onclick={() => passwordVisible = !passwordVisible}>
            <svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6"
              stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" focusable="false">
              {#if passwordVisible}
                <path d="M3 3l18 18M10.6 6.1A10.7 10.7 0 0 1 12 6c5.8 0 9 6 9 6a13.6 13.6 0 0 1-2.7 3.2M6.2 7.7A14.3 14.3 0 0 0 3 12s3.2 6 9 6a10.2 10.2 0 0 0 4.3-1" />
                <path d="M10.1 10.1a2.7 2.7 0 0 0 3.8 3.8" />
              {:else}
                <path d="M3 12s3.2-6 9-6 9 6 9 6-3.2 6-9 6-9-6-9-6Z" />
                <circle cx="12" cy="12" r="2.7" />
              {/if}
            </svg>
          </button>
        </div>
        {#if registering}<span class="shell-hint" id="password-help">Da 12 a 128 caratteri.</span>{/if}
      </div>

      {#if failure}
        <p class="shell-alert" role="alert" tabindex="-1" bind:this={failureMessage}>{failure}</p>
      {/if}

      <button class="shell-button shell-primary" type="submit" disabled={pending}>
        {#if pending}Attendi…
        {:else if mode === 'setup'}Crea account Owner
        {:else if mode === 'register'}Crea account
        {:else}Accedi{/if}
      </button>
      {#if onCancel}<button class="shell-button shell-plain" type="button" onclick={onCancel} disabled={pending}>Torna all’accesso</button>{/if}
    </form>
  </div>
  <div class="access-art" aria-hidden="true"></div>
</section>
