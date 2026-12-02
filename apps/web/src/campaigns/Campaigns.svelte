<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { validateTextInput } from '../ui/text-input';
  import type { Account } from '../auth/account';
  import type { LiveClient, LiveState } from '../live/client';
  import { api } from '../ui/api';
  import CampaignWorkspace from './CampaignWorkspace.svelte';
  import { campaignError, errorStatus, getCampaigns, roleLabel } from './api';
  import type { Campaign } from './api';
  import { latestRequest } from './view';
  import './campaign.css';

  let { account, pendingInvite, dismissInvite, live, liveState, settingsRevision, onShowStatus,
    contextTitle = $bindable(), builderFocused = $bindable(false), campaignActive = $bindable(false) }: {
    account: Account;
    pendingInvite?: string;
    dismissInvite: () => void;
    live: LiveClient;
    liveState: LiveState;
    settingsRevision?: number;
    onShowStatus: (trigger: HTMLButtonElement) => void;
    contextTitle: string;
    builderFocused?: boolean;
    campaignActive?: boolean;
  } = $props();

  let campaigns = $state<Campaign[] | null>(null);
  let campaignId = $state<string | null>(null);
  let campaignName = $state('');
  let inviteCode = $state('');
  let action = $state<'create' | 'join' | null>(null);
  let problem = $state('');
  let notice = $state('');
  let loadError = $state('');
  let heading = $state<HTMLHeadingElement>();
  let area = $state<HTMLDivElement>();
  let selectedTitle = $state('Campagna');
  let disposed = false;
  const requests = latestRequest();
  const nameInput = $derived(validateTextInput(campaignName, 100));

  async function load() {
    const request = requests.begin();
    loadError = '';
    try {
      const { campaigns: entries } = await getCampaigns(request.signal);
      if (request.current()) campaigns = entries;
    } catch (error) {
      if (request.current()) {
        campaigns = null;
        loadError = campaignError(error, 'Impossibile caricare le campagne.');
      }
    }
  }

  function select(id: string) {
    requests.cancel();
    problem = '';
    notice = '';
    selectedTitle = 'Campagna';
    campaignId = id;
  }

  async function returnToCampaigns(lostAccess = false) {
    campaignId = null;
    campaigns = null;
    notice = lostAccess ? 'L’accesso alla campagna è terminato.' : '';
    void load();
    await tick();
    if (!disposed) heading?.focus();
  }

  async function create(event: SubmitEvent) {
    event.preventDefault();
    if (action || !nameInput.value || nameInput.error) return;
    action = 'create';
    problem = '';
    try {
      const created = await api<Campaign>('/campaigns', {method: 'POST', body: {name: nameInput.value}});
      if (disposed) return;
      campaignName = '';
      select(created.id);
    } catch (error) {
      problem = campaignError(error, 'La campagna non è stata creata. Riprova.');
    } finally {
      action = null;
    }
  }

  function invitationToken(value: string) {
    const input = value.trim();
    if (!input.includes('#')) return input;
    return new URLSearchParams(input.split('#', 2)[1]).get('campaign') ?? '';
  }

  async function join(value: string) {
    if (action) return;
    const token = invitationToken(value);
    if (!token) {
      problem = 'Inserisci un link o codice di invito alla campagna.';
      return;
    }
    action = 'join';
    problem = '';
    try {
      const joined = await api<Campaign>('/campaign-invites/accept', {method: 'POST', body: {token}});
      if (disposed) return;
      dismissInvite();
      inviteCode = '';
      if (campaignId && area?.querySelector('.campaign-workspace:is([data-pwa-update-blocked], :has([data-pwa-update-blocked]))')) {
        notice = 'Invito accettato. Trovi la nuova campagna nell’elenco.';
      } else {
        select(joined.id);
      }
    } catch (error) {
      switch (errorStatus(error)) {
        case 404:
          problem = 'L’invito è scaduto, è stato revocato o ha esaurito gli utilizzi.';
          break;
        case 409:
          problem = 'Fai già parte di questa campagna.';
          break;
        default:
          problem = campaignError(error, 'Impossibile accettare l’invito. Riprova.');
      }
    } finally {
      action = null;
    }
  }

  $effect(() => {
    campaignActive = campaignId !== null;
    live.select(campaignId);
  });

  $effect(() => {
    contextTitle = campaignId ? selectedTitle : 'Campagne';
  });

  onMount(() => {
    function foreground() {
      if (!document.hidden && !campaignId) void load();
    }
    void load();
    document.addEventListener('visibilitychange', foreground);
    window.addEventListener('online', foreground);
    return () => {
      disposed = true;
      live.select(null);
      requests.cancel();
      document.removeEventListener('visibilitychange', foreground);
      window.removeEventListener('online', foreground);
    };
  });
</script>

<div class="campaign-area" bind:this={area}
  data-pwa-update-blocked={action !== null || campaignName || inviteCode || pendingInvite ? '' : undefined}>
  {#if pendingInvite && !builderFocused}
    <section class="campaign-panel invite-prompt" aria-labelledby="campaign-invitation">
      <h2 id="campaign-invitation">Invito a una campagna</h2>
      <p class="campaign-muted">Accedi alla campagna associata all’invito con il tuo account.</p>
      <div class="campaign-actions">
        <button type="button" class="campaign-primary" disabled={action !== null} onclick={() => join(pendingInvite ?? '')}>
          {action === 'join' ? 'Accesso in corso…' : 'Accetta invito'}
        </button>
        <button type="button" disabled={action !== null} onclick={() => { dismissInvite(); problem = ''; }}>Ignora</button>
      </div>
    </section>
  {/if}

  {#if problem && !builderFocused}<p class="campaign-problem" role="alert">{problem}</p>{/if}

  {#if campaignId}
    {#if notice && !builderFocused}<p class="campaign-feedback" role="status">{notice}</p>{/if}
    {#key `${account.id}/${campaignId}`}
      <CampaignWorkspace {campaignId} canPublishInstance={account.role === 'owner'} {live} {liveState} {settingsRevision}
        onBack={returnToCampaigns} {onShowStatus} bind:contextTitle={selectedTitle} bind:builderFocused />
    {/key}
  {:else}
    <header class="campaign-heading campaign-masthead">
      <h1 tabindex="-1" bind:this={heading}>Campagne</h1>
    </header>
    {#if notice}<p class="campaign-directory-notice campaign-muted" role="status">{notice}</p>{/if}
    <div class="campaign-directory">
      <section class="campaign-directory-list" aria-labelledby="campaign-directory-title" aria-busy={campaigns === null && !loadError}>
        <h2 id="campaign-directory-title">Le tue campagne</h2>
        {#if loadError}
          <p class="campaign-problem" role="alert">{loadError}</p>
          <button type="button" class="campaign-retry" onclick={load}>Riprova</button>
        {:else if campaigns === null}
          <p class="campaign-muted" role="status">Caricamento campagne…</p>
        {:else if campaigns.length === 0}
          <div class="campaign-panel campaign-empty">
            <h2>Non fai ancora parte di una campagna</h2>
            <p class="campaign-muted">Crea una campagna o unisciti con un invito.</p>
          </div>
        {:else}
          <div class="campaign-directory-links">
            <a href="#campaign-name">Nuova campagna</a>
            <a href="#campaign-invite-code">Unisciti a una campagna</a>
          </div>
          <ul class="campaign-directory-rows">
            {#each campaigns as campaign (campaign.id)}
              <li>
                <button class="campaign-entry" type="button" onclick={() => select(campaign.id)}>
                  <span class="campaign-entry-name">{campaign.name}</span>
                  <span class="campaign-entry-role">{roleLabel(campaign.role)}</span>
                  <span class="campaign-entry-arrow" aria-hidden="true">→</span>
                </button>
              </li>
            {/each}
          </ul>
        {/if}
      </section>
      <div class="campaign-directory-actions">
        <section class="campaign-panel" aria-labelledby="new-campaign-title">
          <h2 id="new-campaign-title">Nuova campagna</h2>
          <form class="campaign-form" onsubmit={create}>
            <label for="campaign-name">Nome della campagna</label>
            <input id="campaign-name" bind:value={campaignName} required disabled={action !== null}
              aria-invalid={Boolean(nameInput.error)} aria-describedby={nameInput.error ? 'campaign-name-error' : undefined} />
            {#if nameInput.error}<p id="campaign-name-error" class="campaign-problem" role="alert">{nameInput.error}</p>{/if}
            <button type="submit" class="campaign-primary" disabled={action !== null || !nameInput.value || Boolean(nameInput.error)}>
              {action === 'create' ? 'Creazione in corso…' : 'Crea campagna'}
            </button>
          </form>
        </section>
        <section class="campaign-panel" aria-labelledby="join-campaign-title">
          <h2 id="join-campaign-title">Unisciti a una campagna</h2>
          <form class="campaign-form" onsubmit={(event) => { event.preventDefault(); void join(inviteCode); }}>
            <label for="campaign-invite-code">Link o codice di invito</label>
            <input id="campaign-invite-code" bind:value={inviteCode} required disabled={action !== null}
              autocomplete="off" data-op-ignore autocapitalize="none" spellcheck="false" />
            <button type="submit" disabled={action !== null || !inviteCode.trim()}>
              {action === 'join' ? 'Accesso in corso…' : 'Unisciti'}
            </button>
          </form>
        </section>
      </div>
    </div>
  {/if}
</div>
