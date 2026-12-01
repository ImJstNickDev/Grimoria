<script lang="ts">
  import { onMount, tick, untrack } from 'svelte';
  import CampaignCatalog from '../catalog/CampaignCatalog.svelte';
  import RulePolicy from '../builder/RulePolicy.svelte';
  import { hasUnsavedWizardStep, isGuidedBuilder, newBuilderSession } from '../builder/draft-session';
  import Assets from '../assets/Assets.svelte';
  import LiveWorkspace from '../live/LiveWorkspace.svelte';
  import type { LiveCheckpoint, LiveClient, LiveState } from '../live/client';
  import Settings from '../settings/Settings.svelte';
  import { campaignModules, personalSettings } from '../settings/api';
  import { api } from '../ui/api';
  import CampaignAudit from './CampaignAudit.svelte';
  import CampaignInvites from './CampaignInvites.svelte';
  import Characters from './Characters.svelte';
  import Participants from './Participants.svelte';
  import { campaignDate, campaignError, campaignPath, errorStatus, roleLabel } from './api';
  import type { Campaign, People } from './api';
  import { characterDraftPending, inviteDraftPending, newCharacterDraft, newIdentityDraft, newInviteDraft } from './drafts';
  import { campaignPages, latestRequest } from './view';
  import type { CampaignPage } from './view';

  let { campaignId, canPublishInstance, live, liveState, settingsRevision = 0, onBack,
    contextTitle = $bindable(), builderFocused = $bindable(false) }: {
    campaignId: string;
    canPublishInstance: boolean;
    live: LiveClient;
    liveState: LiveState;
    settingsRevision?: number;
    onBack: (lostAccess?: boolean) => void;
    contextTitle: string;
    builderFocused?: boolean;
  } = $props();

  let campaign = $state<Campaign | null>(null);
  let people = $state<People | null>(null);
  let modules = $state<Awaited<ReturnType<typeof campaignModules>>['modules']>([]);
  let assetsManagement = $state<boolean | null>(null);
  let density = $state<'comfortable' | 'compact'>('comfortable');
  let currentPage = $state<CampaignPage>('live');
  let revision = $state(0);
  let loadError = $state('');
  let problem = $state('');
  let writing = $state(false);
  let characterDraft = $state(newCharacterDraft());
  let builderSession = $state(newBuilderSession());
  let identityDraft = $state(newIdentityDraft());
  let inviteDraft = $state(newInviteDraft());
  let confirmingEnd = $state(false);
  let title = $state<HTMLHeadingElement>();
  let pageTitle = $state<HTMLHeadingElement>();
  let catalogPanel = $state<HTMLDivElement>();
  let characterPanel = $state<HTMLDivElement>();
  let confirmButton = $state<HTMLButtonElement>();
  let endButton = $state<HTMLButtonElement>();
  let focusPageAfterRefresh = $state(false);
  let disposed = false;
  let seenRevision: number | undefined;
  let seenSettingsRevision = 0;
  let wasReconnecting = false;
  let focusedTitle = false;
  let openingCheckpoint: LiveCheckpoint | undefined;
  const requests = latestRequest();

  const builderDirty = $derived(builderSession.buffer?.dirty || hasUnsavedWizardStep(builderSession.wizard) || builderSession.provisional !== null);
  const dirty = $derived(writing || identityDraft.dirty || identityDraft.writing || characterDraftPending(characterDraft) || inviteDraftPending(inviteDraft) || builderDirty);
  const builderAvailable = $derived(modules.some(module => module.id === 'character-builder' && module.available));
  const pages = $derived(campaign ? campaignPages(campaign, modules) : []);
  const sectionName = $derived(pages.find(page => page.id === currentPage)?.label);
  const compendiumAvailable = $derived(pages.some(page => page.id === 'compendium'));
  const guided = $derived(Boolean(campaign && builderAvailable && currentPage === 'characters' && isGuidedBuilder(builderSession.view)));
  const players = $derived((people?.people ?? [])
    .filter(person => person.role === 'player').map(person => ({id: person.accountId, name: person.displayName})));
  const matchedLiveState = $derived(liveState.campaignId === campaignId ? liveState : undefined);

  $effect(() => {
    builderFocused = guided;
    contextTitle = guided ? 'Character Builder' : campaign && sectionName ? campaign.name + ' · ' + sectionName : 'Campagna';
  });

  $effect(() => {
    if (campaign && !builderAvailable) builderSession = newBuilderSession();
  });

  function clearProjection() {
    requests.cancel();
    openingCheckpoint = undefined;
    campaign = null;
    people = null;
    modules = [];
    confirmingEnd = false;
    revision += 1;
  }

  function revoke() {
    builderSession = newBuilderSession();
    clearProjection();
    onBack(true);
  }

  async function refresh(clear = false, initial = false) {
    if (clear) clearProjection();
    const request = requests.begin();
    const path = campaignPath(campaignId);
    loadError = '';
    try {
      if (initial && matchedLiveState?.status !== 'ready') {
        // A cursor read before the REST projection lets its first live snapshot
        // confirm that no visible campaign event occurred in between.
        const checkpoint = await api<{sessionId: string | null; sync: {mode: string; cursor: string | null}}>(
          `${path}/sync`, {signal: request.signal},
        ).catch(() => undefined);
        if (!request.current() || disposed) return;
        if (checkpoint?.sync?.mode === 'snapshot' && (checkpoint.sessionId === null || typeof checkpoint.sessionId === 'string')
          && (checkpoint.sync.cursor === null || typeof checkpoint.sync.cursor === 'string')) {
          openingCheckpoint = {sessionId: checkpoint.sessionId, cursor: checkpoint.sync.cursor};
        }
      }
      const [nextCampaign, nextPeople, nextModules, nextDensity] = await Promise.all([
        api<Campaign>(path, {signal: request.signal}),
        api<People>(`${path}/people`, {signal: request.signal}),
        campaignModules(campaignId, request.signal),
        personalSettings(campaignId, request.signal),
      ]);
      if (!request.current() || disposed) return;
      const availablePages = campaignPages(nextCampaign, nextModules.modules);
      if (!availablePages.some(page => page.id === currentPage)) currentPage = 'live';
      assetsManagement = availablePages.some(page => page.id === 'assets') ? nextCampaign.role === 'dm' : null;
      campaign = nextCampaign;
      people = nextPeople;
      modules = nextModules.modules;
      density = nextDensity.effectiveDensity;
    } catch (error) {
      if (!request.current() || disposed) return;
      const status = errorStatus(error);
      if (status === 401 || status === 403 || status === 404) {
        revoke();
      } else {
        clearProjection();
        loadError = campaignError(error, 'Impossibile aggiornare la campagna.');
      }
    }
  }

  function updated(clear = false) {
    if (!clear) revision += 1;
    void refresh(clear);
  }

  function canLeaveCatalog() {
    return !catalogPanel?.querySelector('[data-pwa-update-blocked]') ||
      window.confirm('Vuoi uscire dal Compendium e scartare le modifiche non salvate?');
  }

  function canLeavePage(next?: CampaignPage) {
    if (!canLeaveCatalog()) return false;
    if (characterPanel?.querySelector('[data-builder-writing]')) return false;
    if (next === 'characters') return true;
    const pendingCharacters = currentPage === 'characters' && characterPanel?.querySelector('[data-pwa-update-blocked]');
    if (builderDirty || pendingCharacters) {
      if (!window.confirm('Vuoi uscire da Personaggi e scartare le modifiche non salvate?')) return false;
      builderSession.buffer = null;
      builderSession.wizard = null;
    }
    return true;
  }

  async function navigate(page: CampaignPage) {
    if (page !== currentPage && !canLeavePage(page)) return;
    currentPage = page;
    problem = '';
    confirmingEnd = false;
    await tick();
    pageTitle?.focus();
  }

  function beforeUnload(event: BeforeUnloadEvent) {
    if (builderDirty || characterPanel?.querySelector('[data-builder-writing], [data-builder-dirty]')) {
      event.preventDefault();
      event.returnValue = true;
    }
  }

  function openCharacterFromCatalog(id: string) {
    if (!builderAvailable || !canLeavePage()) return;
    builderSession = {...newBuilderSession(), view: {type: 'sheet', id}};
    currentPage = 'characters';
  }

  async function showEndConfirmation(open: boolean) {
    confirmingEnd = open;
    await tick();
    (open ? confirmButton : endButton)?.focus();
  }

  async function manageSession(end: boolean) {
    if (!campaign?.capabilities.manageLiveSession || writing) return;
    const active = campaign.liveSession;
    if (end && !active) return;
    writing = true;
    problem = '';
    const base = `${campaignPath(campaignId)}/sessions`;
    try {
      await api(end && active ? `${base}/${active.id}/end` : base, {method: 'POST', body: {}});
      if (disposed) return;
      confirmingEnd = false;
      focusPageAfterRefresh = true;
      updated();
    } catch (error) {
      problem = errorStatus(error) === 404 && end
        ? 'La sessione risulta già chiusa.'
        : campaignError(error, 'Non è stato possibile aggiornare la sessione.');
      if (!disposed) updated();
    } finally {
      writing = false;
    }
  }

  $effect(() => {
    const state = matchedLiveState;
    if (!state) return;
    if (state.status === 'revoked') {
      untrack(revoke);
      return;
    }
    if (state.status === 'reconnecting' && !wasReconnecting) {
      wasReconnecting = true;
      untrack(() => {
        builderSession.needsReferenceCheck = true;
        clearProjection();
      });
    } else if (state.status !== 'reconnecting') {
      wasReconnecting = false;
    }
    const invalidation = state.invalidation;
    if (invalidation && invalidation.revision !== seenRevision) {
      seenRevision = invalidation.revision;
      const {initialSnapshot} = invalidation;
      if (initialSnapshot && openingCheckpoint && initialSnapshot.sessionId === openingCheckpoint.sessionId
        && initialSnapshot.cursor === openingCheckpoint.cursor) {
        openingCheckpoint = undefined;
        return;
      }
      if (invalidation.reset || invalidation.kinds.some(kind => kind !== 'notifications.changed')) {
        untrack(() => {
          const concealed = invalidation.kinds.includes('catalog.concealed');
          if (concealed || invalidation.reset) builderSession.needsReferenceCheck = true;
          updated(invalidation.reset || invalidation.kinds.includes('membership.revoked') || concealed);
        });
      }
    }
  });

  $effect(() => {
    if (title && !focusedTitle) {
      focusedTitle = true;
      title.focus();
    }
  });

  $effect(() => {
    if (focusPageAfterRefresh && pageTitle && campaign) {
      focusPageAfterRefresh = false;
      pageTitle.focus();
    }
  });

  $effect(() => {
    if (settingsRevision !== seenSettingsRevision) {
      seenSettingsRevision = settingsRevision;
      untrack(updated);
    }
  });

  onMount(() => {
    function foreground() {
      if (!document.hidden) updated();
    }
    void refresh(false, true);
    document.addEventListener('visibilitychange', foreground);
    window.addEventListener('online', foreground);
    return () => {
      disposed = true;
      builderFocused = false;
      requests.cancel();
      document.removeEventListener('visibilitychange', foreground);
      window.removeEventListener('online', foreground);
    };
  });
</script>

<svelte:window onbeforeunload={beforeUnload} />

<section class="campaign-workspace" data-density={density} data-pwa-update-blocked={dirty || confirmingEnd ? '' : undefined}
  data-builder-dirty={builderDirty ? '' : undefined}>
  {#if !guided}
    <button type="button" class="campaign-back" onclick={() => { if (canLeavePage()) onBack(); }}><span aria-hidden="true">←</span> Tutte le campagne</button>
    {#if campaign}
      <header class="campaign-heading workspace-heading">
        <h1 tabindex="-1" bind:this={title}>{campaign.name}</h1>
        <p class="campaign-muted">{roleLabel(campaign.role)}</p>
      </header>
    {/if}
  {/if}
  <div class="campaign-workspace-grid" class:campaign-single={!campaign || guided}>
    {#if campaign && !guided}
      <nav class="campaign-navigation" aria-label="Navigazione campagna">
        {#each pages as page (page.id)}
          <button type="button" aria-current={currentPage === page.id ? 'page' : undefined} aria-controls="campaign-page" onclick={() => navigate(page.id)}>{page.label}</button>
        {/each}
      </nav>
    {/if}
    <section class="campaign-page campaign-stack" id="campaign-page" aria-labelledby={campaign && !guided ? 'campaign-page-title' : undefined}>
      {#if campaign && !guided}
        <h2 tabindex="-1" id="campaign-page-title" bind:this={pageTitle}>{sectionName}</h2>
        {#if currentPage === 'live'}
          <section class="campaign-panel live-session-card" aria-label="Stato sessione">
            {#if campaign.liveSession}
              <div>
                <p class="session-status session-live">Sessione in corso</p>
                <p class="campaign-muted">Aperta il <time datetime={campaign.liveSession.startedAt}>{campaignDate.format(new Date(campaign.liveSession.startedAt))}</time></p>
              </div>
              {#if campaign.capabilities.manageLiveSession}
                <button type="button" aria-expanded={confirmingEnd} disabled={writing || confirmingEnd} bind:this={endButton} onclick={() => showEndConfirmation(true)}>Chiudi sessione</button>
                {#if confirmingEnd}
                  <div class="campaign-inline session-confirmation">
                    <p class="campaign-muted">La sessione si chiuderà per tutti i partecipanti.</p>
                    <div class="campaign-actions">
                      <button type="button" class="campaign-danger" disabled={writing} bind:this={confirmButton} onclick={() => manageSession(true)}>Conferma chiusura</button>
                      <button type="button" disabled={writing} onclick={() => showEndConfirmation(false)}>Annulla</button>
                    </div>
                  </div>
                {/if}
              {/if}
            {:else}
              <p class="session-status">Nessuna sessione in corso</p>
              {#if campaign.capabilities.manageLiveSession}
                <button type="button" class="campaign-primary" disabled={writing} onclick={() => manageSession(false)}>{writing ? 'Avvio in corso…' : 'Avvia sessione'}</button>
              {/if}
            {/if}
          </section>
          {#if problem}<p class="campaign-problem" role="alert">{problem}</p>{/if}
        {/if}
      {/if}
      {#if matchedLiveState}
        <LiveWorkspace {live} state={matchedLiveState} {campaignId}
          isDungeonMaster={campaign ? campaign.role === 'dm' : undefined} {players}
          visible={currentPage === 'live' && campaign !== null} />
      {/if}
      {#if campaign}
        {#if currentPage === 'characters' && people}
          <div bind:this={characterPanel}>
            <Characters bind:draft={characterDraft} bind:session={builderSession} {campaign} {people} {revision}
              {builderAvailable} {compendiumAvailable} onUpdate={updated} />
          </div>
        {:else if currentPage === 'people' && people}
          <Participants bind:draft={identityDraft} {campaign} {people} {revision} onUpdate={updated} />
        {:else if currentPage === 'invites' && (campaign.capabilities.invitePlayers || campaign.capabilities.inviteDungeonMasters)}
          <CampaignInvites bind:draft={inviteDraft} {campaign} {revision} onUpdate={updated} />
        {:else if currentPage === 'compendium'}
          <div bind:this={catalogPanel}>
            <CampaignCatalog {campaignId} canManage={campaign.role === 'dm'} {canPublishInstance} {revision}
              onOpenCharacter={builderAvailable ? openCharacterFromCatalog : undefined} />
          </div>
        {:else if currentPage === 'settings' && campaign.role === 'dm'}
          <Settings scope="campaign" {campaignId} onUpdate={updated} />
          {#if builderAvailable}<RulePolicy {campaignId} isDm {revision} onUpdate={updated} />{/if}
        {:else if currentPage === 'audit' && campaign.role === 'dm'}
          <CampaignAudit {campaignId} {revision} people={people?.people ?? []} />
        {/if}
      {:else if loadError}
        <p class="campaign-problem" role="alert">{loadError}</p>
        <button type="button" onclick={() => refresh()}>Riprova</button>
      {:else}
        <div class="campaign-workspace-pending">
          {#if matchedLiveState?.status === 'reconnecting'}
            <p class="campaign-muted" role="status">Riconnessione alla diretta…</p>
            <button type="button" class="campaign-retry" onclick={() => refresh()}>Verifica ora</button>
          {:else}
            <p class="campaign-muted" role="status">Verifica dell’accesso alla campagna…</p>
          {/if}
        </div>
      {/if}
      {#if currentPage === 'assets' && assetsManagement !== null}
        {#key assetsManagement}
          <Assets {campaignId} canManage={assetsManagement} invalidation={revision} paused={!campaign} />
        {/key}
      {/if}
    </section>
  </div>
</section>
