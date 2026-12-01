<script lang="ts">
  import { onDestroy, tick } from 'svelte';
  import Campaigns from '../campaigns/Campaigns.svelte';
  import NotificationInbox from '../live/NotificationInbox.svelte';
  import { createLiveClient, initialLiveState, type LiveState } from '../live/client';
  import Settings from '../settings/Settings.svelte';
  import { personalSettings } from '../settings/api';
  import type { Invite } from './invite-links';
  import { canManageInstance, instanceRoles, type Account } from './account';
  import Admin from './Admin.svelte';

  interface Props {
    account: Account;
    invite?: Invite;
    signingOut: boolean;
    logoutFailure: string;
    onSignOut: () => void;
    onAccountChange: () => void;
    dismissInvite: () => void;
  }
  type Page = 'campaigns' | 'profile' | 'admin' | 'instance';

  let { account, invite, signingOut, logoutFailure, onSignOut, onAccountChange, dismissInvite }: Props = $props();
  const pages: Record<Page, string> = {
    campaigns: 'Campagne',
    profile: 'Profilo',
    admin: 'Amministrazione',
    instance: 'Impostazioni istanza',
  };
  let page = $state<Page>('campaigns');
  let navigationOpen = $state(false);
  let mobileSummary = $state<HTMLElement>();
  let density = $state<'compact' | 'comfortable'>('comfortable');
  let settingsRevision = $state(0);
  let liveState = $state<LiveState>(initialLiveState);
  let content = $state<HTMLDivElement>();
  const live = createLiveClient({
    onChange: (state) => liveState = state,
    onSessionInvalid: () => onAccountChange(),
  });

  const admin = $derived(canManageInstance(account));
  const activePage = $derived(!admin && (page === 'admin' || page === 'instance') ? 'campaigns' : page);

  onDestroy(() => live.stop());

  $effect(() => {
    if (invite?.kind === 'campaign') page = 'campaigns';
  });

  async function navigate(next: Page) {
    const current = activePage === next;
    const wasOpen = navigationOpen;
    navigationOpen = false;
    page = next;
    await tick();
    if (current) {
      if (wasOpen) mobileSummary?.focus();
      return;
    }
    const heading = content?.querySelector<HTMLHeadingElement>(':scope > div:not([hidden]) h1');
    heading?.focus();
  }

  async function applyDensity(signal?: AbortSignal) {
    try {
      density = (await personalSettings(undefined, signal)).effectiveDensity;
    } catch {
      // The workspace can run with comfortable spacing if preferences are unavailable.
    }
  }

  function settingsUpdated() {
    settingsRevision += 1;
    void applyDensity();
  }

  $effect(() => {
    const controller = new AbortController();
    void applyDensity(controller.signal);
    return () => controller.abort();
  });
</script>

{#snippet navigation(className: string)}
  <nav aria-label="Area di lavoro" class={className}>
    {#each Object.entries(pages) as [key, label] (key)}
      {#if admin || key === 'campaigns' || key === 'profile'}
        <button type="button" aria-current={activePage === key ? 'page' : undefined}
          onclick={() => navigate(key as Page)}>{label}</button>
      {/if}
    {/each}
  </nav>
{/snippet}

<div class="account-workspace" data-density={density}>
  <div class="workspace-bar">
    {@render navigation('workspace-nav workspace-nav-wide')}
    <details class="workspace-nav-mobile" bind:open={navigationOpen}>
      <summary bind:this={mobileSummary}>{pages[activePage]}</summary>
      {@render navigation('workspace-nav')}
    </details>
    <div class="workspace-user">
      <button class="shell-button" type="button" onclick={onSignOut} disabled={signingOut}>
        {signingOut ? 'Uscita…' : 'Esci'}
      </button>
    </div>
  </div>

  <NotificationInbox state={liveState} {live} />
  {#if logoutFailure}<p class="shell-alert" role="alert">{logoutFailure}</p>{/if}
  {#if invite?.kind === 'register'}
    <aside class="shell-panel shell-message">
      <p>Per usare l’invito e creare un nuovo account, esci dall’account attuale.</p>
      <button class="shell-button" type="button" onclick={dismissInvite}>Ignora invito</button>
    </aside>
  {/if}

  <div bind:this={content}>
    <div hidden={activePage !== 'campaigns'}>
      <Campaigns {account} pendingInvite={invite?.kind === 'campaign' ? invite.token : undefined} {dismissInvite} {live} {liveState} {settingsRevision} />
    </div>
    {#if activePage !== 'campaigns'}
      <div>
        {#if activePage === 'admin'}
          <Admin viewer={account} onOwnAccountChange={onAccountChange} />
        {:else if activePage === 'instance'}
          <h1 class="shell-view-title" tabindex="-1">Impostazioni istanza</h1>
          <Settings scope="instance" onUpdate={settingsUpdated} />
        {:else}
          <h1 class="shell-view-title" tabindex="-1">Il tuo profilo</h1>
          <div class="shell-panel profile">
            <h2>{account.name}</h2>
            <p>@{account.username} · {instanceRoles[account.role]}</p>
          </div>
          <Settings scope="personal" onUpdate={settingsUpdated} />
        {/if}
      </div>
    {/if}
  </div>
</div>
