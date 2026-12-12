<script lang="ts">
  import { onMount, setContext, tick, untrack } from 'svelte';
  import CombatPlayer from '../combat/CombatPlayer.svelte';
  import { createCombatSession } from '../combat/session.svelte';
  import type { CombatSceneContext } from '../combat/api';
  import type CombatWorkspace from '../combat/CombatWorkspace.svelte';
  import CampaignCatalog from '../catalog/CampaignCatalog.svelte';
  import RulePolicy from '../builder/RulePolicy.svelte';
  import { hasUnsavedWizardStep, newBuilderSession } from '../builder/draft-session';
  import Assets from '../assets/Assets.svelte';
  import { getInstallContext } from '../install-context';
  import LiveWorkspace from '../live/LiveWorkspace.svelte';
  import {rollRevisionContext} from '../narrative/rolls';
  import {createNarrativeSession, narrativeSessionKey} from '../narrative/drafts';
  import NarrativeWorkspace from '../narrative/NarrativeWorkspace.svelte';
  import NotificationInbox from '../live/NotificationInbox.svelte';
  import type { LiveCheckpoint, LiveClient, LiveState } from '../live/client';
  import Settings from '../settings/Settings.svelte';
  import { campaignModules, personalSettings } from '../settings/api';
  import { api } from '../ui/api';
  import HorizontalNavigation from '../ui/HorizontalNavigation.svelte';
  import Icon from '../ui/Icon.svelte';
  import DeclareRest from '../game/rest/DeclareRest.svelte';
  import GameplayPolicyForm from '../game/GameplayPolicyForm.svelte';
  import { createProfileDraftStore, profileDraftContext } from '../game/profile-draft';
  import CampaignAudit from './CampaignAudit.svelte';
  import CampaignInvites from './CampaignInvites.svelte';
  import Characters from './Characters.svelte';
  import Participants from './Participants.svelte';
  import { campaignDate, campaignError, campaignPath, errorStatus, roleLabel } from './api';
  import type { Campaign, People } from './api';
  import { characterDraftPending, inviteDraftPending, newCharacterDraft, newIdentityDraft, newInviteDraft } from './drafts';
  import { campaignNavigation, campaignPages, latestRequest } from './view';
  import type { CampaignPage } from './view';

  let { campaignId, canPublishInstance, live, liveState, settingsRevision = 0, onBack, onShowStatus,
    contextTitle = $bindable(), builderFocused = $bindable(false) }: {
    campaignId: string;
    canPublishInstance: boolean;
    live: LiveClient;
    liveState: LiveState;
    settingsRevision?: number;
    onBack: (lostAccess?: boolean) => void;
    onShowStatus: (trigger: HTMLButtonElement) => void;
    contextTitle: string;
    builderFocused?: boolean;
  } = $props();

  let campaign = $state<Campaign | null>(null);
  let people = $state<People | null>(null);
  let modules = $state<Awaited<ReturnType<typeof campaignModules>>['modules']>([]);
  let assetsManagement = $state<boolean | null>(null);
  let density = $state<'comfortable' | 'compact'>('comfortable');
  let currentPage = $state<CampaignPage>();
  let narrowCombat = $state(false);
  let charactersWorkspace = $state<ReturnType<typeof Characters>>();
  const returnToCharacters = $derived(currentPage === 'characters' ? charactersWorkspace?.sheetReturnAction() : undefined);
  let preferActiveSheet = $state(true);
  let revision = $state(0);
  let narrativeRevision = $state(0);
  let combatRevision = $state(0);
  let combatRollRevision = $state(0);
  let combatLibraryRevision = $state(0);
  let loadedCombatLibraryRevision = -1;
  let narrativeDisplaying = $state(false);
  let CombatPanel = $state<typeof CombatWorkspace>();
  let combatImportError = $state(false);
  let combatScene = $state.raw<{campaignId: string; context: CombatSceneContext}>();
  const combat = createCombatSession(() => campaignId);
  let combatScope = $derived(campaign && people && (campaign.role === 'dm' ? currentPage === 'combat' : !!campaign.liveSession)
    ? [campaignId, campaign.role, campaign.liveSession?.id, people.viewerAccountId, people.activeCharacterId].join('/')
    : undefined);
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
  let workspace = $state<HTMLElement>();
  let pageOutlet = $state<HTMLElement>();
  let characterPanel = $state<HTMLDivElement>();
  let secondaryNavigation = $state<HTMLDetailsElement>();
  let secondaryTrigger = $state<HTMLElement>();
  let playerFooter = $state<HTMLElement>();
  let playerFooterHeight = $state(0);
  let playerFooterInFlow = $state(false);
  let confirmButton = $state<HTMLButtonElement>();
  let endButton = $state<HTMLButtonElement>();
  let focusPageAfterRefresh = $state(false);
  let disposed = false;
  let seenRevision: number | undefined;
  let seenSettingsRevision = 0;
  let wasReconnecting = false;
  let readySessionId: string | null | undefined;
  let focusedTitle = false;
  let openingCheckpoint: LiveCheckpoint | undefined;
  const narrativeSession = createNarrativeSession();
  setContext(narrativeSessionKey, narrativeSession);
  setContext(rollRevisionContext, () => combatRollRevision);
  const requests = latestRequest();
  const profileDrafts = createProfileDraftStore(() => campaign?.role === 'player' && people?.activeCharacterId
    ? {campaignId, accountId: people.viewerAccountId, characterId: people.activeCharacterId}
    : undefined);
  setContext(profileDraftContext, profileDrafts);
  const studio = getInstallContext(navigator) === 'studio';

  const builderDirty = $derived(builderSession.buffer?.dirty || hasUnsavedWizardStep(builderSession.wizard) || builderSession.provisional !== null);
  const dirty = $derived(writing || identityDraft.dirty || identityDraft.writing || characterDraftPending(characterDraft) || inviteDraftPending(inviteDraft) || builderDirty);
  const builderAvailable = $derived(modules.some(module => module.id === 'character-builder' && module.available));
  const navigation = $derived(campaign ? campaignNavigation(campaign, modules, narrowCombat && currentPage === 'combat') : undefined);
  const sectionName = $derived(navigation?.pages.find(page => page.id === currentPage)?.label);
  const compendiumAvailable = $derived(Boolean(navigation?.pages.some(page => page.id === 'compendium')));
  const dedicatedBuilder = $derived(currentPage === 'characters' && (!campaign || builderAvailable)
    && (builderSession.view?.type === 'opening-guided' || builderSession.view?.type === 'draft'));
  const players = $derived((people?.people ?? [])
    .filter(person => person.role === 'player').map(person => ({id: person.accountId, name: person.displayName})));
  const matchedLiveState = $derived(liveState.campaignId === campaignId ? liveState : undefined);

  $effect(() => {
    builderFocused = dedicatedBuilder;
    contextTitle = dedicatedBuilder ? 'Character Builder' : campaign && sectionName ? campaign.name + ' · ' + sectionName : 'Campagna';
  });

  $effect(() => {
    if (campaign && !builderAvailable) builderSession = newBuilderSession();
  });

  $effect(() => {
    const scope = combatScope;
    void combatRevision;
    const loadLibrary = combatLibraryRevision !== loadedCombatLibraryRevision;
    loadedCombatLibraryRevision = combatLibraryRevision;
    untrack(() => {
      combat.restrict(scope);
      if (scope) void combat.refresh(!loadLibrary);
    });
  });

  async function loadCombatPanel() {
    combatImportError = false;
    try {
      CombatPanel = (await import('../combat/CombatWorkspace.svelte')).default;
    } catch {
      combatImportError = true;
    }
  }

  $effect(() => {
    if (currentPage === 'combat' && !CombatPanel) untrack(() => void loadCombatPanel());
  });

  $effect(() => {
    if (currentPage !== 'combat' || campaign?.role !== 'dm'
      || !campaign.liveSession || !compendiumAvailable || combatScene?.campaignId !== campaignId) combatScene = undefined;
  });

  function clearProjection(preserveProfileDraft = false) {
    requests.cancel();
    combat.restrict();
    narrativeDisplaying = false;
    if (!preserveProfileDraft) profileDrafts.clear();
    openingCheckpoint = undefined;
    campaign = null;
    people = null;
    modules = [];
    confirmingEnd = false;
    revision += 1;
  }

  function revoke() {
    narrativeSession.clear();
    builderSession = newBuilderSession();
    clearProjection();
    onBack(true);
  }

  async function refresh(clear = false, initial = false, preserveProfileDraft = false) {
    if (clear) clearProjection(preserveProfileDraft);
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
        personalSettings(campaignId, request.signal, studio),
      ]);
      if (!request.current() || disposed) return;
      const availablePages = campaignPages(nextCampaign, nextModules.modules);
      if (!availablePages.some(page => page.id === currentPage)) {
        currentPage = nextCampaign.role === 'player' ? 'characters' : 'live';
      }
      assetsManagement = availablePages.some(page => page.id === 'assets') ? nextCampaign.role === 'dm' : null;
      campaign = nextCampaign;
      people = nextPeople;
      profileDrafts.restrict();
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

  function updated(clear = false, preserveProfileDraft = false) {
    if (!clear) revision += 1;
    void refresh(clear, false, preserveProfileDraft);
  }

  function canLeavePage(next?: CampaignPage) {
    if (writing || identityDraft.writing || characterDraft.writing || inviteDraft.writing
      || characterPanel?.querySelector('[data-builder-writing]')
      || pageOutlet?.querySelector('[data-pwa-update-blocked] [aria-busy="true"]')) return false;

    const pendingCharacters = currentPage === 'characters' && characterPanel?.querySelector('[data-pwa-update-blocked]');
    if (builderDirty || pendingCharacters) {
      if (!window.confirm('Vuoi uscire da Personaggi e scartare le modifiche non salvate?')) return false;
      builderSession.buffer = null;
      builderSession.wizard = null;
      builderSession.provisional = null;
      return true;
    }
    const pendingPage = currentPage !== 'live' && Array.from(pageOutlet?.querySelectorAll<HTMLElement>('[data-pwa-update-blocked]') ?? [])
      .some(element => element.checkVisibility() && !(next && element.closest('.n-workspace')));
    if (currentPage === 'compendium' && pendingPage) {
      return window.confirm('Vuoi uscire dal Compendium e scartare le modifiche non salvate?');
    }
    if (next ? pendingPage : dirty || workspace?.querySelector('[data-pwa-update-blocked]')) {
      return window.confirm('Vuoi scartare le modifiche non salvate in questa sezione?');
    }
    return true;
  }

  async function navigate(page: CampaignPage) {
    const openActiveSheet = campaign?.role === 'player' && page === 'characters';
    const leavingCharacterView = openActiveSheet && (!preferActiveSheet || builderSession.view?.type === 'sheet');
    if ((page !== currentPage || leavingCharacterView) && !canLeavePage(page)) return;
    if (currentPage === 'characters' && page !== currentPage) {
      builderSession.printingPanelScope = null;
      builderSession.languagePanelScope = null;
    }
    if (openActiveSheet) {
      preferActiveSheet = true;
      if (builderSession.view?.type === 'sheet') builderSession.view = null;
    }
    if (secondaryNavigation) secondaryNavigation.open = false;
    currentPage = page;
    problem = '';
    confirmingEnd = false;
    await tick();
    const sheetTitle = page === 'characters' && characterPanel?.querySelector<HTMLElement>('.game-sheet-title');
    if (sheetTitle) sheetTitle.focus();
    else pageTitle?.focus();
  }

  function closeSecondaryNavigation(event: KeyboardEvent) {
    if (event.key !== 'Escape' || !secondaryNavigation?.open) return;
    event.preventDefault();
    event.stopPropagation();
    secondaryNavigation.open = false;
    secondaryTrigger?.focus();
  }

  function closeOutsideSecondaryNavigation(event: PointerEvent) {
    if (secondaryNavigation?.open && event.target instanceof Node && !secondaryNavigation.contains(event.target)) {
      secondaryNavigation.open = false;
    }
  }

  function leaveSecondaryNavigation(event: FocusEvent) {
    if (secondaryNavigation?.open && event.relatedTarget instanceof Node && !secondaryNavigation.contains(event.relatedTarget)) {
      secondaryNavigation.open = false;
    }
  }

  function beforeUnload(event: BeforeUnloadEvent) {
    if (builderDirty || characterPanel?.querySelector('[data-builder-writing], [data-builder-dirty]') || workspace?.querySelector(':is(.n-workspace, .combat-dm) [data-pwa-update-blocked]')) {
      event.preventDefault();
      event.returnValue = true;
    }
  }

  function openCharacterFromCatalog(id: string) {
    if (!builderAvailable || !canLeavePage()) return;
    builderSession = {...newBuilderSession(), view: {type: 'sheet', id}};
    currentPage = 'characters';
  }

  async function openSceneFromCatalog(context: CombatSceneContext) {
    if (campaign?.role !== 'dm' || !campaign.liveSession) return;
    const id = campaignId;
    await navigate('combat');
    if (campaignId === id && currentPage === 'combat' && campaign?.role === 'dm' && campaign.liveSession) {
      combatScene = {campaignId: id, context};
    }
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
      readySessionId = undefined;
      untrack(() => {
        builderSession.needsReferenceCheck = true;
        clearProjection(Boolean(narrativeSession.active().returnPoint));
      });
    } else if (state.status !== 'reconnecting') {
      wasReconnecting = false;
    }
    const sessionChanged = state.status === 'ready' && readySessionId !== undefined && readySessionId !== state.sessionId;
    if (state.status === 'ready') readySessionId = state.sessionId;
    const invalidation = state.invalidation;
    if (invalidation && invalidation.revision !== seenRevision) {
      seenRevision = invalidation.revision;
      const {initialSnapshot} = invalidation;
      if (initialSnapshot && openingCheckpoint && initialSnapshot.sessionId === openingCheckpoint.sessionId
        && initialSnapshot.cursor === openingCheckpoint.cursor) {
        openingCheckpoint = undefined;
        return;
      }
      const sheetChanges = invalidation.kinds.includes('character.sheet_changed');
      if (sheetChanges || invalidation.kinds.some(kind => kind.startsWith('narrative.'))) untrack(() => narrativeRevision++);
      if (sheetChanges || invalidation.kinds.includes('narrative.rolls')) untrack(() => combatRollRevision++);
      if (invalidation.kinds.includes('combat.library')) untrack(() => combatLibraryRevision++);
      const combatChanges = invalidation.kinds.some(kind => kind.startsWith('combat.'));
      if (combatChanges || (sheetChanges && untrack(() => Boolean(combat.view?.active)))) {
        untrack(() => combatRevision++);
      }
      if (invalidation.reset || invalidation.kinds.some(kind => kind !== 'notifications.changed' && !kind.startsWith('narrative.') && !kind.startsWith('combat.'))) {
        untrack(() => {
          const concealed = invalidation.kinds.includes('catalog.concealed');
          const membershipRevoked = invalidation.kinds.includes('membership.revoked');
          if (concealed || invalidation.reset) builderSession.needsReferenceCheck = true;
          // A session transition still clears all server projections. The local
          // typed patch is usable only after the new profile and epoch are read.
          updated(invalidation.reset || membershipRevoked || concealed, (sessionChanged || Boolean(narrativeSession.active().returnPoint)) && !membershipRevoked && !concealed);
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

  $effect(() => {
    const footer = playerFooter;
    if (!footer) return;
    const viewport = window.visualViewport;
    function measure() {
      if (!footer) return;
      const height = footer.getBoundingClientRect().height;
      const visibleHeight = viewport?.height ?? window.innerHeight;
      const keyboardInset = window.innerHeight - visibleHeight * (viewport?.scale ?? 1);
      playerFooterHeight = height;
      playerFooterInFlow = keyboardInset >= 80 || visibleHeight < Math.max(300, height + 80);
    }
    const observer = new ResizeObserver(measure);
    observer.observe(footer);
    window.addEventListener('resize', measure);
    viewport?.addEventListener('resize', measure);
    measure();
    return () => {
      observer.disconnect();
      window.removeEventListener('resize', measure);
      viewport?.removeEventListener('resize', measure);
    };
  });

  onMount(() => {
    const narrow = window.matchMedia('(max-width: 560px)');
    const updateNarrow = () => narrowCombat = narrow.matches;
    updateNarrow();
    narrow.addEventListener('change', updateNarrow);
    function foreground() {
      if (!document.hidden) updated();
    }
    void refresh(false, true);
    document.addEventListener('visibilitychange', foreground);
    window.addEventListener('online', foreground);
    return () => {
      disposed = true;
      narrativeSession.clear();
      profileDrafts.clear();
      builderFocused = false;
      requests.cancel();
      combat.restrict();
      narrow.removeEventListener('change', updateNarrow);
      document.removeEventListener('visibilitychange', foreground);
      window.removeEventListener('online', foreground);
    };
  });
</script>

<svelte:window onbeforeunload={beforeUnload} />
<svelte:document onpointerdown={closeOutsideSecondaryNavigation} />

<section class="campaign-workspace" class:sheet-open={!!returnToCharacters} bind:this={workspace} data-density={density}
  style:--campaign-footer-space={playerFooterInFlow ? '0px' : `${playerFooterHeight}px`}
  data-pwa-update-blocked={dirty || confirmingEnd ? '' : undefined}
  data-builder-dirty={builderDirty ? '' : undefined}>
  {#if !dedicatedBuilder}
    <header class="campaign-header">
      <button type="button" class="campaign-back campaign-directory-back" onclick={() => {
        if (returnToCharacters) {
          if (canLeavePage('characters')) void returnToCharacters();
        } else if (canLeavePage()) onBack();
      }}>
        <Icon name="arrow-left" /><span>{returnToCharacters ? 'Tutti i personaggi' : 'Tutte le campagne'}</span>
      </button>
      {#if campaign}
        <div class="campaign-header-title">
          <h1 tabindex="-1" bind:this={title}>{campaign.name}</h1>
          <p class="campaign-muted">{roleLabel(campaign.role)}</p>
        </div>
      {/if}
      <div class="campaign-header-actions">
        <button type="button" class="campaign-header-control" aria-label="Stato del server" title="Stato del server" aria-controls="server-status"
          onclick={(event) => onShowStatus(event.currentTarget)}><Icon name="activity" /></button>
        {#if navigation?.secondary.length}
          <details class="campaign-secondary-navigation" bind:this={secondaryNavigation} onfocusout={leaveSecondaryNavigation}>
            <summary class="campaign-header-control" title="Altre sezioni" bind:this={secondaryTrigger} onkeydown={closeSecondaryNavigation}>
              <Icon name="menu" /><span>Altre sezioni</span>
            </summary>
            <nav aria-label="Altre sezioni della campagna">
              {#each navigation.secondary as page (page.id)}
                <button type="button" aria-current={currentPage === page.id ? 'page' : undefined} aria-controls="campaign-page"
                  onclick={() => navigate(page.id)} onkeydown={closeSecondaryNavigation}>{page.label}</button>
              {/each}
            </nav>
          </details>
        {/if}
      </div>
    </header>
    {#if campaign?.role === 'dm' && navigation}
      <HorizontalNavigation class="campaign-navigation campaign-dm-navigation" label="Navigazione campagna"
        placement="top" destinations={navigation.primary} current={currentPage} controls="campaign-page" onNavigate={navigate} />
    {/if}
    <NotificationInbox state={matchedLiveState} {live} />
  {/if}
  <section class="campaign-page campaign-stack" id="campaign-page" class:combat-page={currentPage === 'combat'} bind:this={pageOutlet}
    aria-labelledby={campaign && !dedicatedBuilder ? 'campaign-page-title' : undefined}>
    {#if campaign && !dedicatedBuilder}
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
        {#if campaign.role === 'dm' && builderAvailable && campaign.liveSession}
          {#key campaign.liveSession.id}<DeclareRest {campaignId} {revision} onUpdate={updated} />{/key}
        {/if}
        {#if problem}<p class="campaign-problem" role="alert">{problem}</p>{/if}
      {/if}
    {/if}
    {#if campaign && people && navigation?.pages.some(p => p.id === 'rtdungeon')}
      {#key [campaignId,campaign.role,people.viewerAccountId,people.activeCharacterId].join('/')}
        <NarrativeWorkspace bind:displaying={narrativeDisplaying} {campaignId} isDm={campaign.role === 'dm'} accountId={people.viewerAccountId} revision={revision + narrativeRevision} page={currentPage} onNavigate={navigate}/>
      {/key}
    {/if}
    {#if matchedLiveState}
      <LiveWorkspace {live} state={matchedLiveState} {campaignId}
        isDungeonMaster={campaign ? campaign.role === 'dm' : undefined} {players}
        visible={currentPage === 'live' && campaign !== null} />
    {/if}
    {#if campaign}
      {#if currentPage === 'characters' && people}
        <div bind:this={characterPanel}>
          <Characters bind:this={charactersWorkspace} bind:draft={characterDraft} bind:session={builderSession} {campaign} {people} {revision} {combatRevision}
            {builderAvailable} {compendiumAvailable} bind:preferActiveSheet onUpdate={updated} />
        </div>
      {:else if currentPage === 'people' && people}
        <Participants bind:draft={identityDraft} {campaign} {people} {revision} onUpdate={updated} />
      {:else if currentPage === 'invites' && (campaign.capabilities.invitePlayers || campaign.capabilities.inviteDungeonMasters)}
        <CampaignInvites bind:draft={inviteDraft} {campaign} {revision} onUpdate={updated} />
      {:else if currentPage === 'compendium'}
        <CampaignCatalog {campaignId} canManage={campaign.role === 'dm'} {canPublishInstance} {revision}
          onOpenCharacter={builderAvailable ? openCharacterFromCatalog : undefined}
          sceneRevision={combatRevision}
          onOpenCombatScene={campaign.role === 'dm' && campaign.liveSession ? openSceneFromCatalog : undefined} />
      {:else if currentPage === 'combat' && campaign.role === 'dm' && people}
        {#if CombatPanel}
          <CombatPanel {campaignId} session={combat} people={people.people} {compendiumAvailable} {revision} {combatRevision}
            rollsRevision={combatRollRevision} scene={combatScene?.context} onSceneClose={() => combatScene = undefined} />
        {:else if combatImportError}
          <p role="alert" class="campaign-problem">Impossibile aprire il combattimento.</p>
          <button type="button" class="campaign-retry" onclick={loadCombatPanel}>Riprova</button>
        {:else}
          <p class="campaign-muted" role="status">Apertura del combattimento…</p>
        {/if}
      {:else if currentPage === 'settings' && campaign.role === 'dm'}
        <Settings scope="campaign" {campaignId} onUpdate={updated} />
        <GameplayPolicyForm {campaignId} {revision} onUpdate={updated} />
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
  {#if campaign?.role === 'player' && navigation && !dedicatedBuilder}
    <footer class="campaign-player-footer" class:in-flow={playerFooterInFlow} bind:this={playerFooter}>
      {#key combatScope}
        <CombatPlayer {campaignId} session={combat} revision={combatRollRevision} suppressed={narrativeDisplaying} />
      {/key}
      <HorizontalNavigation class="campaign-navigation campaign-player-navigation" label="Navigazione campagna"
        placement="bottom" destinations={navigation.primary} current={currentPage} controls="campaign-page" onNavigate={navigate}
        inFlow />
    </footer>
  {/if}
</section>
