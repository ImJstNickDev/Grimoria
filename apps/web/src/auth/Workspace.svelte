<script lang="ts">
  import { onDestroy, tick } from 'svelte';
  import Campaigns from '../campaigns/Campaigns.svelte';
  import { createLiveClient, initialLiveState, type LiveState } from '../live/client';
  import Settings from '../settings/Settings.svelte';
  import { personalSettings } from '../settings/api';
  import type { Invite } from './invite-links';
  import { canManageInstance, instanceRoles, type Account } from './account';
  import AdminCatalog from '../catalog/AdminCatalog.svelte';
  import Admin from './Admin.svelte';

  interface Props {
    account: Account;
    invite?: Invite;
    signingOut: boolean;
    logoutFailure: string;
    onSignOut: () => void;
    onShowStatus: (trigger: HTMLButtonElement) => void;
    onAccountChange: () => void;
    dismissInvite: () => void;
    contextTitle: string;
    builderFocused?: boolean;
    campaignActive?: boolean;
  }
  type Page = 'campaigns' | 'profile' | 'admin' | 'instance' | 'manuals';

  let { account, invite, signingOut, logoutFailure, onSignOut, onShowStatus, onAccountChange, dismissInvite,
    contextTitle = $bindable(), builderFocused = $bindable(false), campaignActive = $bindable(false) }: Props = $props();
  const pages: Record<Page, string> = {
    campaigns: 'Campagne',
    profile: 'Profilo',
    admin: 'Amministrazione',
    instance: 'Impostazioni istanza',
    manuals: 'Manuali',
  };
  let page = $state<Page>('campaigns');
  let mobileNavigation = $state<HTMLDetailsElement>();
  let mobileSummary = $state<HTMLElement>();
  let density = $state<'compact' | 'comfortable'>('comfortable');
  let settingsRevision = $state(0);
  let liveState = $state<LiveState>(initialLiveState);
  let content = $state<HTMLDivElement>();
  let changingSection = $state<HTMLDivElement>();
  let creatingInvite = $state(false);
  let campaignTitle = $state('Campagne');
  const live = createLiveClient({
    onChange: (state) => liveState = state,
    onSessionInvalid: () => onAccountChange(),
  });

  const admin = $derived(canManageInstance(account));
  function canVisit(key: string) {
    if (key === 'manuals') return account.role === 'owner';
    return admin || key === 'campaigns' || key === 'profile';
  }
  const activePage = $derived(canVisit(page) ? page : 'campaigns');

  onDestroy(() => {
    builderFocused = false;
    campaignActive = false;
    live.stop();
  });

  $effect(() => {
    contextTitle = activePage === 'campaigns' ? campaignTitle : pages[activePage];
  });

  $effect(() => {
    if (invite?.kind === 'campaign' && !creatingInvite && !hasUnsavedChanges()) page = 'campaigns';
  });

  function hasUnsavedChanges() {
    // The campaign stays mounted. Only this outlet is replaced during navigation.
    return Boolean(changingSection?.querySelector('[data-pwa-update-blocked]'));
  }

  function canDiscardSection(signOut = false) {
    if (creatingInvite) return false;
    if (content?.querySelector('[data-builder-writing]')) return false;
    if (changingSection?.querySelector('[data-uncopied-invite]')) {
      return window.confirm('Vuoi uscire da questa sezione? Il link di registrazione e le eventuali modifiche non salvate andranno persi.');
    }
    if (signOut && content?.querySelector('[data-builder-dirty]')) {
      return window.confirm('Vuoi uscire dall’account e scartare le modifiche non salvate?');
    }
    return !hasUnsavedChanges() || window.confirm('Vuoi scartare le modifiche non salvate in questa sezione?');
  }

  async function navigate(next: Page) {
    const current = activePage === next;
    if (!current && !canDiscardSection()) return;
    const wasOpen = mobileNavigation?.open;
    if (mobileNavigation) mobileNavigation.open = false;
    page = next;
    await tick();
    if (current) {
      if (wasOpen) mobileSummary?.focus();
      return;
    }
    const heading = content?.querySelector<HTMLHeadingElement>(':scope > div:not([hidden]) h1');
    heading?.focus();
  }

  function closeNavigation(event: KeyboardEvent) {
    if (event.key !== 'Escape' || !mobileNavigation?.open) return;
    event.preventDefault();
    event.stopPropagation();
    mobileNavigation.open = false;
    mobileSummary?.focus();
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

{#snippet navigation(mobile: boolean)}
  <nav aria-label="Area di lavoro" class="workspace-nav" class:workspace-nav-wide={!mobile}>
    {#each Object.entries(pages) as [key, label] (key)}
      {#if canVisit(key)}
        <button type="button" aria-current={activePage === key ? 'page' : undefined}
          disabled={creatingInvite && activePage !== key} onclick={() => navigate(key as Page)} onkeydown={mobile ? closeNavigation : undefined}>{label}</button>
      {/if}
    {/each}
  </nav>
{/snippet}

<div class="account-workspace" data-density={density}>
  {#if !campaignActive}
  <div class="workspace-bar">
    {@render navigation(false)}
    <details class="workspace-nav-mobile" bind:this={mobileNavigation}>
      <summary bind:this={mobileSummary} onkeydown={closeNavigation}>{pages[activePage]}</summary>
      {@render navigation(true)}
    </details>
    <div class="workspace-user">
      <button class="shell-button" type="button" onclick={() => { if (canDiscardSection(true)) onSignOut(); }} disabled={signingOut || creatingInvite}>
        {signingOut ? 'Uscita…' : 'Esci'}
      </button>
    </div>
  </div>

  {#if logoutFailure}<p class="shell-alert" role="alert">{logoutFailure}</p>{/if}
  {#if invite?.kind === 'register'}
    <aside class="shell-panel shell-message">
      <p>Per usare l’invito e creare un nuovo account, esci dall’account attuale.</p>
      <button class="shell-button" type="button" onclick={dismissInvite}>Ignora invito</button>
    </aside>
  {/if}
  {/if}

  <div bind:this={content}>
    <div hidden={activePage !== 'campaigns'}>
      <Campaigns {account} pendingInvite={invite?.kind === 'campaign' ? invite.token : undefined} {dismissInvite} {live} {liveState}
        {settingsRevision} bind:contextTitle={campaignTitle} bind:builderFocused bind:campaignActive {onShowStatus} />
    </div>
    {#if activePage !== 'campaigns'}
      <div class:instance-settings-page={activePage === 'instance'} bind:this={changingSection}>
        {#if activePage === 'admin'}
          <Admin viewer={account} onOwnAccountChange={onAccountChange} bind:creating={creatingInvite} />
        {:else if activePage === 'manuals'}
          <h1 class="shell-view-title" tabindex="-1">Manuali</h1>
          <AdminCatalog />
        {:else if activePage === 'instance'}
          <h1 class="shell-view-title" tabindex="-1">Impostazioni istanza</h1>
          <Settings scope="instance" onUpdate={settingsUpdated} />
        {:else}
          <div class="profile-page">
            <h1 class="shell-view-title" tabindex="-1">Il tuo profilo</h1>
            <div class="profile">
              <h2>{account.name}</h2>
              <p>@{account.username} · {instanceRoles[account.role]}</p>
            </div>
            <Settings scope="personal" onUpdate={settingsUpdated} />
          </div>
        {/if}
      </div>
    {/if}
  </div>
</div>
