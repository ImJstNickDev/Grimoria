<script lang="ts">
  import { onDestroy, onMount, tick, untrack } from 'svelte';
  import { api, errorMessage } from '../ui/api';
  import AccountRow from './AccountRow.svelte';
  import type { Account, ManagedAccount } from './account';
  import { inviteFragment } from './invite-links';

  interface InstanceInvite {
    id: string;
    maxUses: number;
    remainingUses: number;
    expiresAt: string;
    revoked: boolean;
    createdAt: string;
  }

  interface Props {
    viewer: Account;
    onOwnAccountChange: () => void;
    creating: boolean;
  }

  let { viewer, onOwnAccountChange, creating = $bindable() }: Props = $props();
  let accounts = $state<ManagedAccount[]>();
  let invites = $state<InstanceInvite[]>();
  let accountsError = $state('');
  let invitesError = $state('');
  let maxUses = $state<number | undefined>(1);
  let expiresInHours = $state<number | undefined>(72);
  let loadingInvites = $state(false);
  let newLink = $state('');
  let newInviteId = $state('');
  let disposed = false;
  let createRequest: AbortController | undefined;
  let copyMessage = $state('');
  let copied = $state(false);
  let revoking = $state('');
  let statusTime = $state(Date.now());
  let linkField = $state<HTMLInputElement>();
  let createButton = $state<HTMLButtonElement>();
  let refreshButton = $state<HTMLButtonElement>();
  const dates = new Intl.DateTimeFormat('it-IT', { dateStyle: 'medium', timeStyle: 'short' });
  const owner = $derived(viewer.role === 'owner');
  const uncopiedInvite = $derived(owner && Boolean(newLink) && !copied);

  async function loadAccounts(signal?: AbortSignal) {
    accountsError = '';
    try {
      accounts = (await api<{ accounts: ManagedAccount[] }>('/admin/accounts', { signal })).accounts;
    } catch (error) {
      if (!signal?.aborted) accountsError = errorMessage(error, 'Impossibile caricare gli account.');
    }
  }

  async function loadInvites(signal?: AbortSignal) {
    if (loadingInvites) return;
    loadingInvites = true;
    invitesError = '';
    try {
      const next = (await api<{ invites: InstanceInvite[] }>('/admin/invites', { signal })).invites;
      if (disposed || !owner || signal?.aborted) return;
      invites = next;
      if (newInviteId && !next.some(invite => invite.id === newInviteId && !invite.revoked)) clearInvite();
      statusTime = Date.now();
    } catch (error) {
      if (!signal?.aborted) invitesError = errorMessage(error, 'Impossibile caricare gli inviti.');
    } finally {
      loadingInvites = false;
    }
  }

  $effect(() => {
    if (!owner) {
      createRequest?.abort();
      invites = undefined;
      clearInvite();
      return;
    }
    const controller = new AbortController();
    untrack(() => void loadInvites(controller.signal));
    return () => controller.abort();
  });

  onMount(() => {
    const controller = new AbortController();
    void loadAccounts(controller.signal);
    const clock = setInterval(() => statusTime = Date.now(), 15_000);
    return () => {
      controller.abort();
      clearInterval(clock);
    };
  });

  onDestroy(() => {
    disposed = true;
    createRequest?.abort();
    creating = false;
    clearInvite();
  });

  function updateAccount(updated: ManagedAccount) {
    accounts = accounts?.map((row) => row.id === updated.id ? updated : row);
    if (updated.id === viewer.id) onOwnAccountChange();
  }

  async function createInvite(event: SubmitEvent) {
    event.preventDefault();
    if (!owner || creating || revoking || loadingInvites) return;
    if (uncopiedInvite && !window.confirm('Vuoi creare un altro invito? Il link di registrazione precedente andrà perso.')) return;
    const request = new AbortController();
    createRequest = request;
    creating = true;
    invitesError = '';
    copyMessage = '';

    try {
      const { token, ...invite } = await api<InstanceInvite & { token: string }>('/admin/invites', {
        method: 'POST',
        body: { maxUses, expiresInHours },
        signal: request.signal,
      });
      if (request.signal.aborted || !owner) return;
      copied = false;
      newInviteId = invite.id;
      newLink = new URL(inviteFragment('register', token), window.location.origin).href;
      invites = [invite, ...(invites ?? [])];
      statusTime = Date.now();
      maxUses = 1;
      expiresInHours = 72;
      await tick();
      linkField?.focus();
    } catch (error) {
      if (!request.signal.aborted) invitesError = errorMessage(error, 'Impossibile creare l’invito. Verifica durata e utilizzi.');
    } finally {
      createRequest = undefined;
      if (!disposed) creating = false;
    }
  }

  async function copyInvite() {
    const link = newLink;
    try {
      await navigator.clipboard.writeText(link);
      if (newLink !== link) return;
      copied = true;
      copyMessage = 'Link copiato.';
    } catch {
      if (newLink !== link) return;
      linkField?.focus();
      linkField?.select();
      copyMessage = 'Copia il link dal campo selezionato.';
    }
  }

  function clearInvite() {
    newLink = '';
    newInviteId = '';
    copyMessage = '';
    copied = false;
  }

  function copySelection(event: ClipboardEvent) {
    const field = event.currentTarget as HTMLInputElement;
    if (event.isTrusted && field.selectionStart === 0 && field.selectionEnd === field.value.length) copied = true;
  }

  async function hideInvite() {
    clearInvite();
    await tick();
    createButton?.focus();
  }

  async function revokeInvite(invite: InstanceInvite) {
    if (revoking || creating || loadingInvites) return;
    const active = document.activeElement;
    revoking = invite.id;
    invitesError = '';

    try {
      await api(`/admin/invites/${invite.id}`, { method: 'DELETE', body: {} });
      if (newInviteId === invite.id) clearInvite();
      await loadInvites();
    } catch (error) {
      invitesError = errorMessage(error, 'Impossibile revocare l’invito.');
    } finally {
      revoking = '';
      await tick();
      if (!active?.isConnected && document.activeElement === document.body) refreshButton?.focus();
    }
  }

  function inviteStatus(invite: InstanceInvite, now: number) {
    if (invite.revoked) return 'Revocato';
    if (Date.parse(invite.expiresAt) <= now) return 'Scaduto';
    if (!invite.remainingUses) return 'Esaurito';
    return 'Attivo';
  }
</script>

<div class="account-admin" data-uncopied-invite={uncopiedInvite ? '' : undefined}
  data-pwa-update-blocked={creating || revoking || uncopiedInvite || (owner && (maxUses !== 1 || expiresInHours !== 72)) ? "" : undefined}>
  <header class="admin-heading">
    <h1 class="shell-view-title" tabindex="-1">Amministrazione</h1>
    {#if owner}
      <a class="shell-button shell-plain admin-jump" href="#instance-invite-heading">Vai agli inviti</a>
    {/if}
  </header>
  <section class="admin-section" aria-labelledby="accounts-heading">
    <h2 id="accounts-heading">Account dell’istanza</h2>
    <p class="section-description">La sospensione revoca le sessioni attive dell’account.</p>
    {#if accountsError}
      <p class="shell-alert" role="alert">{accountsError}</p>
      <button class="shell-button" type="button" onclick={() => loadAccounts()}>Riprova</button>
    {:else if accounts}
      <ul class="account-rows">
        {#each accounts as account (account.id)}
          <AccountRow {account} {viewer} onSave={updateAccount} />
        {/each}
      </ul>
    {:else}
      <p role="status">Caricamento degli account…</p>
    {/if}
  </section>

  {#if owner}
    <section class="admin-section" aria-labelledby="instance-invite-heading">
      <h2 id="instance-invite-heading" tabindex="-1">Inviti all’istanza</h2>
      <p class="section-description">Chi riceve il link può creare un account utente.</p>
      <form class="invite-options" onsubmit={createInvite}>
        <label class="shell-field">
          Utilizzi
          <input type="number" min="1" max="1000" required bind:value={maxUses} />
        </label>
        <label class="shell-field">
          Validità in ore
          <input type="number" min="1" max="720" required bind:value={expiresInHours} />
        </label>
        <button class="shell-button shell-primary" type="submit" bind:this={createButton} disabled={loadingInvites || creating || !!revoking}>{creating ? 'Creazione…' : 'Crea invito'}</button>
      </form>

      {#if newLink}
        <section class="invite-result" aria-label="Nuovo invito">
          <label class="shell-field">
            Link di registrazione
            <input id="instance-invite-link" type="url" autocomplete="off" data-op-ignore value={newLink}
              readonly spellcheck="false" oncopy={copySelection} bind:this={linkField} />
          </label>
          <p>Il link è disponibile qui una sola volta.</p>
          <div class="shell-actions">
            <button type="button" class="shell-button shell-plain" onclick={copyInvite}>Copia link</button>
            <button type="button" class="shell-button" onclick={hideInvite}>Nascondi</button>
          </div>
          {#if copyMessage}<p role="status">{copyMessage}</p>{/if}
        </section>
      {/if}

      <div class="invite-list-heading">
        <h3 id="invite-list-heading">Inviti creati</h3>
        {#if invites || invitesError}
          <button class="shell-button" type="button" bind:this={refreshButton} disabled={loadingInvites || creating || !!revoking}
            onclick={() => loadInvites()}>Aggiorna elenco</button>
        {/if}
      </div>
      {#if invitesError}<p class="shell-alert" role="alert">{invitesError}</p>{/if}
      {#if invites?.length}
        <ul class="invite-rows" aria-labelledby="invite-list-heading">
          {#each invites as invite (invite.id)}
            {@const state = inviteStatus(invite, statusTime)}
            <li>
              <div class="invite-state">
                <strong class:available={state === 'Attivo'}>{state}</strong>
                <span class="shell-hint">{invite.remainingUses} su {invite.maxUses} utilizzi residui</span>
              </div>
              <div class="invite-dates" id={`invite-dates-${invite.id}`}>
                <span>Creato <time datetime={invite.createdAt}>{dates.format(new Date(invite.createdAt))}</time></span>
                <span>Scadenza <time datetime={invite.expiresAt}>{dates.format(new Date(invite.expiresAt))}</time></span>
              </div>
              {#if state === 'Attivo'}
                <button class="shell-button shell-danger invite-revoke" type="button" aria-describedby={`invite-dates-${invite.id}`}
                  disabled={loadingInvites || creating || !!revoking} onclick={() => revokeInvite(invite)}>
                  {revoking === invite.id ? 'Revoca…' : 'Revoca'}
                </button>
              {/if}
            </li>
          {/each}
        </ul>
      {:else if invites && !invitesError}
        <p class="shell-hint">Non hai ancora creato inviti.</p>
      {:else if !invitesError}
        <p role="status">Caricamento degli inviti…</p>
      {/if}
    </section>
  {/if}
</div>
