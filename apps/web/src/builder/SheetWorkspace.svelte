<script lang="ts">
  import { getContext, onDestroy, tick, untrack } from 'svelte';
  import { campaignDate, campaignPath, type People } from '../campaigns/api';
  import { latestRequest } from '../campaigns/view';
  import { readEntry, type CatalogDetail } from '../catalog/api';
  import EntryFacts from '../catalog/EntryFacts.svelte';
  import GameHistory from '../game/GameHistory.svelte';
  import GameplayPolicyForm from '../game/GameplayPolicyForm.svelte';
  import RuntimeSheetPages from '../game/RuntimeSheetPages.svelte';
  import CharacterRestPanel from '../game/rest/CharacterRestPanel.svelte';
  import type { CharacterRests } from '../game/rest/model';
  import RuntimeVitals from '../game/runtime/RuntimeVitals.svelte';
  import { newCommandId } from '../game/command';
  import { lostHitPointAccess, uncertainHitPointResult } from '../game/hp-api';
  import type { VitalsState } from '../game/hp-model';
  import { profileDraftContext, type ProfileDraftStore } from '../game/profile-draft';
  import { applyRuntime, readRuntime, type RuntimeOperation, type RuntimeResource, type RuntimeRest, type RuntimeView } from '../game/runtime-api';
  import CompanionDialog from '../game/runtime/CompanionDialog.svelte';
  import SheetEffects from '../game/runtime/SheetEffects.svelte';
  import Hero from '../game/runtime/Hero.svelte';
  import LifeState from '../game/runtime/LifeState.svelte';
  import SecondarySections from '../game/runtime/SecondarySections.svelte';
  import Stats from '../game/runtime/Stats.svelte';
  import type { AttackFavorite } from '../game/runtime/model';
  import { hitDice, offensiveFavorite, sheetCompetences, sheetStatistics } from '../game/runtime/sheet-model';
  import Icon from '../ui/Icon.svelte';
  import Pencil from '@lucide/svelte/icons/pencil';
  import { api } from '../ui/api';
  import { builderError, readCatalogKinds, readSheet, referenceKey, type CatalogOption, type EntryRef, type Sheet } from './api';
  import AdvancementBuilder from './AdvancementBuilder.svelte';
  import LifecycleControls from './LifecycleControls.svelte';
  import LegacyPrintingOverrides from './LegacyPrintingOverrides.svelte';
  import TranscribedHitDiceEditor from './TranscribedHitDiceEditor.svelte';
  import './builder.css';
  import './game-sheet.css';
  import '../game/runtime/companion.css';

  import type {SheetTab} from './draft-session';
  let {campaignId, characterId, accountId, isDm, revision, combatRevision = 0, people, onUpdate, rememberedTab, onTab,
    printingPanelScope = $bindable()}: {
    campaignId: string;
    characterId: string;
    rememberedTab?: SheetTab;
    onTab: (tab: SheetTab) => void;
    accountId: string;
    isDm: boolean;
    revision: number;
    combatRevision?: number;
    people: People;
    onUpdate: (clear?: boolean) => void;
    printingPanelScope: string | null;
  } = $props();
  const uid = $props.id();
  const sheetRequests = latestRequest();
  const catalogRequests = latestRequest();
  const entryRequests = latestRequest();
  const portraitRequests = latestRequest();
  const runtimeRequests = latestRequest();
  const runtimeCommits = latestRequest();
  const profileDrafts = getContext<ProfileDraftStore | undefined>(profileDraftContext);
  const tabs = [
    {id: 'general', name: 'Generale'}, {id: 'resources', name: 'Risorse'}, {id: 'magic', name: 'Magia'},
    {id: 'inventory', name: 'Inventario'}, {id: 'profile', name: 'Profilo'},
  ] as const;
  type Tab = typeof tabs[number]['id'];
  const initialTab: Tab = untrack(() => rememberedTab ?? (profileDrafts?.has(characterId) ? 'profile' : 'general'));
  let activeTab = $state<Tab>(initialTab);
  let visitedTabs = $state<Partial<Record<Tab, true>>>({[initialTab]: true});
  let sheet = $state<Sheet | null>(null);
  let catalog = $state<CatalogOption[]>([]);
  let retainedPortrait = $state<string | null>(null);
  let failure = $state('');
  let catalogFailure = $state('');
  let workspace = $state<HTMLElement>();
  let heading = $state<HTMLHeadingElement>();
  let focused = false;
  let latestTab = 0;
  const scrollByTab: Partial<Record<Tab, number>> = {};
  let theme = $state<'light' | 'dark'>('dark');
  let runtime = $state.raw<RuntimeView | null>(null);
  let restView = $state.raw<CharacterRests | null>(null);
  let runtimeProblem = $state('');
  let runtimeLoading = $state(true);
  let writing = $state(false);
  let retry: { key: string; id: string; context: RuntimeView } | null = null;
  let vitals = $state<VitalsState>({view: null, ready: false, problem: ''});
  let dialog = $state<'hp' | 'death' | 'death-correction' | 'inspiration' | null>(null);
  let resumeRest: (() => void) | undefined;
  let effectsOpen = $state(false);
  let statDetail = $state('');
  let resourceDetail = $state<string>();
  let favoriteDetail = $state<AttackFavorite>();
  let favoriteEntry = $state<CatalogDetail>();
  let detailProblem = $state('');
  let favoriteOpener: HTMLButtonElement | undefined;
  let lifeHeading = $state<HTMLHeadingElement>();
  let rest = $state<RuntimeRest | null>(null);
  let collapsed = $state(false);
  let artAboveHeader = $state(false);
  let bodyArt = $state<HTMLDivElement>();
  let marker = $state<HTMLElement>();
  let bar = $state<HTMLDivElement>();
  let content = $state<HTMLDivElement>();
  let tabsShell = $state<HTMLDivElement>();
  let tabStrip = $state<HTMLDivElement>();
  let tabOverflows = $state(false);
  let tabAtEnd = $state(false);
  let portraitFailed = $state(false);

  const level = $derived(sheet?.state.level ?? sheet?.evaluation?.levels?.length ?? sheet?.build.classes?.length);
  const isOwner = $derived(!isDm && accountId === sheet?.accountId);
  const lifecycle = $derived(sheet?.lifecycle);
  const portraitOwner = $derived(people.people.find(person => person.activeCharacterId === characterId));
  const activePortrait = $derived(portraitOwner?.characterIllustrationUrl);
  let retainedFocus = $state<[number,number] | null>(null);
  const focalPoint = $derived(sheet?.status === 'active' ? portraitOwner?.characterIllustrationFocus : retainedFocus);
  let illustrationShortcut = $state(0);

  const canReadRetainedPortrait = $derived(Boolean(sheet && sheet.status !== 'active' && (isOwner || isDm)));
  const portrait = $derived(portraitFailed ? null : sheet?.status === 'active' ? activePortrait : retainedPortrait);
  const referenceMap = $derived(new Map(sheet?.references.map(pin => [referenceKey(pin), pin])));
  const stats = $derived(sheetStatistics(sheet));
  const competences = $derived(sheetCompetences(sheet));
  let effectCount = $state(0);
  const favorites = $derived(runtime?.favorites.map(offensiveFavorite) ?? []);
  const dice = $derived(hitDice(runtime?.resources ?? []));
  const selectedResource = $derived(runtime?.resources.find(resource => resource.id === resourceDetail));
  const life = $derived(vitals.view?.life);
  const down = $derived(vitals.view?.hitPoints.current === 0 && life?.state === 'dying');
  const lifeStatus = $derived(life?.state === 'dying' ? 'down' : life?.state === 'stable' ? 'stable' : life?.state === 'pending' ? 'pending' : undefined);
  const hp = $derived(vitals.view?.hitPoints ?? sheet?.state.hitPoints);
  const canOpenHealth = $derived.by(() => {
    const cap = vitals.view?.capabilities;
    return !!(cap && (cap.applyDamage || cap.applyHealing || cap.grantTemporary
      || cap.editCurrent || cap.editMaximum || cap.editTemporary || cap.configureRules));
  });
  const compact = $derived(activeTab !== 'general' || collapsed);
  const historyLabel: Record<string, string> = {
    activated: 'Scheda attivata',
    'character.effect_applied': 'Effetto applicato',
    'character.effect_corrected': 'Effetto corretto',
    'character.effect_ended': 'Effetto terminato',
    'character.death.declare': 'Esito di morte registrato',
    'character.death.reverse': 'Esito di morte revocato',
    'character.death.finalize': 'Morte confermata, scheda archiviata',
    'character.resurrected': 'Resurrezione registrata',
    'character.advancement.unlock': 'Avanzamento sbloccato',
    'character.advancement.complete': 'Avanzamento completato',
    packMigrated: 'Riferimenti al Compendium aggiornati',
  };

  function referenceName(reference?: EntryRef | null) {
    return reference ? referenceMap.get(referenceKey(reference))?.name : undefined;
  }

  const metadata = $derived.by(() => {
    const references = sheet?.references ?? [];
    const lineages = references.filter(pin => pin.kind === 'lineage').flatMap(pin => pin.name ?? []);
    const classLevels = sheet?.evaluation?.classLevels;
    const classes = classLevels?.length ? classLevels.flatMap(row => {
      const name = referenceName(row.class);
      return name ? [classLevels.length > 1 ? `${name} ${row.level}` : name] : [];
    }) : [...new Set(sheet?.build.classes?.flatMap(ref => referenceName(ref) ?? []) ?? [])];
    const subclasses = references.filter(pin => pin.kind === 'subclass').flatMap(pin => pin.name ?? []);
    return [lineages.length ? lineages.join(' · ') : referenceName(sheet?.build.species), ...classes,
      ...subclasses, level ? `Livello ${level}` : undefined].filter((label): label is string => !!label);
  });

  async function load() {
    const request = sheetRequests.begin();
    failure = '';
    try {
      const next = await readSheet(campaignId, characterId, request.signal);
      if (!request.current()) return;
      sheet = next;
    } catch (error) {
      if (!request.current()) return;
      sheet = null;
      closeOverlays();
      failure = builderError(error, 'La scheda non è disponibile.');
      await tick();
      heading?.focus();
    }
  }

  async function loadCatalog() {
    const request = catalogRequests.begin();
    catalogFailure = '';
    try {
      const entries = await readCatalogKinds(campaignId, ['class'], request.signal);
      if (request.current()) catalog = entries;
    } catch (error) {
      if (!request.current()) return;
      catalog = [];
      catalogFailure = builderError(error, 'Le classi disponibili per l’avanzamento non sono state caricate.');
    }
  }

  async function loadRetainedPortrait() {
    const request = portraitRequests.begin();
    const campaign = campaignPath(campaignId);
    try {
      const result = await api<{url: string | null; focalPoint: [number,number] | null}>(`${campaign}/characters/${encodeURIComponent(characterId)}/illustration`,
        {signal: request.signal});
      if (request.current() && result.url?.startsWith(`/api/v1${campaign}/people/illustrations/`)) { retainedPortrait = result.url; retainedFocus = result.focalPoint; }
    } catch {
      // The authorized profile remains readable when its optional image is unavailable.
    }
  }

  $effect(() => {
    void revision;
    untrack(() => void load());
  });

  $effect(() => {
    void revision;
    if (canReadRetainedPortrait) untrack(() => void loadRetainedPortrait());
    return () => portraitRequests.cancel();
  });

  $effect(() => {
    void revision;
    if (isOwner && lifecycle?.advancement) untrack(() => void loadCatalog());
    return () => catalogRequests.cancel();
  });

  $effect(() => {
    if (heading && !focused) {
      focused = true;
      heading.focus();
    }
  });

  async function refreshRuntime() {
    const request = runtimeRequests.begin();
    runtimeLoading = true;
    runtimeProblem = '';
    try {
      const next = await readRuntime(campaignId, characterId, request.signal);
      if (request.current()) runtime = next;
    } catch (error) {
      if (!request.current()) return;
      runtime = null;
      runtimeProblem = builderError(error, 'Le risorse di gioco non sono disponibili.');
      if (lostHitPointAccess(error)) closeOverlays();
    } finally {
      if (request.current()) runtimeLoading = false;
    }
  }

  $effect(() => {
    void revision;
    void combatRevision;
    untrack(() => void refreshRuntime());
  });

  async function issueRuntimeCommand(operation: RuntimeOperation) {
    const snapshot = runtime;
    if (!snapshot || runtimeLoading || writing) throw new Error('Attendi l’aggiornamento delle risorse.');
    const key = JSON.stringify(operation);
    // Keep an uncertain command's ID and preconditions for a retry of the same intent.
    const attempt = retry?.key === key ? retry : {key, id: newCommandId(), context: snapshot};
    const request = runtimeCommits.begin();
    writing = true;
    try {
      await applyRuntime(campaignId, characterId, attempt.context, operation, attempt.id, request.signal);
      retry = null;
      if (request.current()) onUpdate();
    } catch (error) {
      if (request.current()) {
        retry = uncertainHitPointResult(error) ? attempt : null;
        if (lostHitPointAccess(error)) {
          runtime = null;
          closeOverlays();
          onUpdate(true);
        }
      }
      throw error;
    } finally {
      if (request.current()) {
        await refreshRuntime();
        if (request.current()) writing = false;
      }
    }
  }

  $effect(() => {
    const html = document.documentElement;
    function readTheme() { theme = html.dataset.theme === 'light' ? 'light' : 'dark'; }
    const observer = new MutationObserver(readTheme);
    observer.observe(html, {attributeFilter: ['data-theme']});
    readTheme();
    return () => observer.disconnect();
  });

  $effect(() => {
    void activePortrait;
    void retainedPortrait;
    portraitFailed = false;
  });

  $effect(() => {
    const layer = bar;
    const sheetContent = content;
    const thresholdMarker = marker;
    const artwork = bodyArt;
    const general = activeTab === 'general';
    if (!layer || !sheetContent || (general && !thresholdMarker)) return;
    const nativeClip = CSS.supports('animation-range: exit-crossing');
    let threshold = 0;
    let artEdge = 0;
    let pending = 0;
    const update = () => {
      pending = 0;
      const scroll = window.scrollY;
      const next = general && scroll >= threshold;
      const artAbove = scroll >= artEdge;
      if (collapsed !== next) collapsed = next;
      if (artAboveHeader !== artAbove) artAboveHeader = artAbove;
      if (!nativeClip) {
        const clip = !general || next ? Math.max(0, layer.getBoundingClientRect().bottom - sheetContent.getBoundingClientRect().top) : 0;
        sheetContent.style.clipPath = clip > 0 ? `inset(${clip}px -8px -8px)` : '';
      }
    };
    const measure = () => {
      if (thresholdMarker) threshold = thresholdMarker.getBoundingClientRect().bottom + window.scrollY;
      artEdge = artwork?.offsetHeight ? artwork.getBoundingClientRect().bottom + window.scrollY : 0;
      sheetContent.style.setProperty('--sheet-bar-height', layer.offsetHeight + 'px');
      update();
    };
    const schedule = () => { if (!pending) pending = window.requestAnimationFrame(update); };
    const observer = new ResizeObserver(measure);
    observer.observe(layer);
    if (artwork) observer.observe(artwork);
    if (thresholdMarker?.previousElementSibling) observer.observe(thresholdMarker.previousElementSibling);
    untrack(measure);
    window.addEventListener('scroll', schedule, {passive: true});
    return () => {
      observer.disconnect();
      window.removeEventListener('scroll', schedule);
      window.cancelAnimationFrame(pending);
      sheetContent.style.removeProperty('clip-path');
    };
  });

  function updateTabEdge() {
    if (tabStrip) tabAtEnd = tabStrip.scrollLeft + tabStrip.clientWidth >= tabStrip.scrollWidth - 2;
  }

  function revealTab(tab: Tab) {
    const strip = tabStrip;
    const active = document.getElementById(uid + '-tab-' + tab);
    if (!strip || !active) return;
    const left = active.getBoundingClientRect().left - strip.getBoundingClientRect().left;
    if (left < 0) strip.scrollLeft += left;
    else if (left + active.offsetWidth > strip.clientWidth) strip.scrollLeft += left + active.offsetWidth - strip.clientWidth;
    updateTabEdge();
  }

  function shiftTabs() {
    if (!tabStrip) return;
    const reduced = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    tabStrip.scrollBy({left: (tabAtEnd ? -1 : 1) * tabStrip.clientWidth * .85, behavior: reduced ? 'instant' : 'smooth'});
  }

  $effect(() => {
    const strip = tabStrip;
    const shell = tabsShell;
    if (!strip || !shell) return;
    const measure = () => {
      const trigger = shell.querySelector<HTMLElement>('[data-effects-trigger]');
      const first = strip.firstElementChild as HTMLElement | null;
      const last = strip.lastElementChild as HTMLElement | null;
      if (first && last) tabOverflows = last.offsetLeft + last.offsetWidth - first.offsetLeft > shell.clientWidth - (trigger?.offsetWidth ?? 0) + 1;
      revealTab(activeTab);
    };
    const observer = new ResizeObserver(measure);
    observer.observe(shell);
    observer.observe(strip);
    for (const child of strip.children) observer.observe(child);
    untrack(measure);
    return () => observer.disconnect();
  });

  async function closeVitals() {
    const wasDeath = dialog === 'death' || dialog === 'death-correction';
    const resume = dialog === 'inspiration' ? resumeRest : undefined;
    resumeRest = undefined;
    dialog = null;
    if (resume) {
      await tick();
      resume();
    }
    if (!wasDeath) return;
    await tick();
    if (document.activeElement === document.body || !workspace?.contains(document.activeElement)) {
      const target = lifeHeading?.getClientRects().length ? lifeHeading
        : workspace?.querySelector<HTMLElement>('.hero-extended:not([inert]) .health, .pinned .health');
      target?.focus({preventScroll: true});
    }
  }

  function closeOverlays() {
    resumeRest = undefined;
    dialog = null;
    effectsOpen = false;
    statDetail = '';
    resourceDetail = undefined;
    favoriteDetail = undefined;
    entryRequests.cancel();
  }

  function inspect(title: string) {
    if (title === 'Ispirazione eroica') dialog = 'inspiration';
    else if (title === 'Tiri salvezza contro morte') dialog = 'death';
    else if (runtime?.resources.some(resource => resource.id === title)) {
      detailProblem = '';
      resourceDetail = title;
    } else statDetail = title;
  }

  async function inspectFavorite(favorite: AttackFavorite, trigger: HTMLButtonElement) {
    trigger.focus({preventScroll: true});
    favoriteOpener = trigger;
    favoriteDetail = favorite;
    favoriteEntry = undefined;
    detailProblem = '';
    const request = entryRequests.begin();
    const pin = favorite.reference;
    if (!pin) return;
    const historicalPin=referenceMap.get(referenceKey(pin));
    try {
      const result = await readEntry(campaignId, pin, undefined, request.signal);
      if (!request.current()) return;
      if (result.id === pin.entryId && (!historicalPin || result.releaseId === historicalPin.releaseId) && result.revision === pin.revision
        && result.packId === pin.packId && result.version === pin.packVersion) favoriteEntry = result;
      else detailProblem = 'La revisione fissata sulla scheda non è disponibile.';
    } catch (error) {
      if (request.current()) detailProblem = builderError(error, 'La voce del Compendium non è disponibile.');
    }
  }

  async function closeFavorite() {
    entryRequests.cancel();
    const trigger = favoriteOpener;
    favoriteOpener = undefined;
    favoriteDetail = undefined;
    favoriteEntry = undefined;
    await tick();
    if (trigger?.isConnected) trigger.focus({preventScroll: true});
    else document.getElementById('favorite-attacks-heading')?.focus({preventScroll: true});
  }

  async function changeFavorite(id: string) {
    try {
      await issueRuntimeCommand({kind: 'setFavorite', favoriteId: id, selected: false});
      await closeFavorite();
    } catch (error) {
      detailProblem = builderError(error, 'Preferito non aggiornato.');
    }
  }

  async function changeResource(resource: RuntimeResource, kind: 'spendResource' | 'recoverResource') {
    try {
      detailProblem = '';
      await issueRuntimeCommand({kind, resourceId: resource.id, amount: 1});
    } catch (error) {
      detailProblem = builderError(error, 'Risorsa non aggiornata.');
    }
  }

  async function showTab(tab: Tab) {
    if (activeTab === tab) return;
    const change = ++latestTab;
    scrollByTab[activeTab] = window.scrollY;
    activeTab = tab;
    onTab(tab);
    visitedTabs[tab] = true;
    rest = null;
    collapsed = false;
    await tick();
    if (change !== latestTab) return;
    revealTab(tab);
    window.scrollTo({top: scrollByTab[tab] ?? 0, behavior: 'instant'});
  }

  async function openRest(target: RuntimeRest) {
    await showTab('profile');
    rest = target;
  }

  function tabKey(event: KeyboardEvent, index: number) {
    const next = event.key === 'Home' ? 0
      : event.key === 'End' ? tabs.length - 1
      : event.key === 'ArrowRight' ? (index + 1) % tabs.length
      : event.key === 'ArrowLeft' ? (index - 1 + tabs.length) % tabs.length : null;
    if (next === null) return;
    event.preventDefault();
    const id = tabs[next].id;
    void showTab(id);
    document.getElementById(uid + '-tab-' + id)?.focus();
  }

  onDestroy(() => {
    sheetRequests.cancel();
    catalogRequests.cancel();
    entryRequests.cancel();
    portraitRequests.cancel();
    runtimeRequests.cancel();
    runtimeCommits.cancel();
  });
</script>

{#snippet hero(isCompact: boolean)}
  <Hero compact={isCompact}
    characterName={sheet?.name ?? 'Scheda personaggio'} {metadata}
    down={down} inspired={runtime?.inspiration.available} hp={hp?.current} temp={hp?.temporary} maximum={hp?.maximum}
    metrics={stats.metrics} hitDice={dice} {canOpenHealth}
    onhealth={() => { dialog = 'hp'; }} onprofile={() => void showTab('profile')} oninspect={inspect} />
{/snippet}

<section class="builder-workspace game-sheet" aria-labelledby={uid + '-title'} bind:this={workspace}
  data-builder-writing={writing ? '' : undefined}>
  <h2 class="sheet-sr-only game-sheet-title" id={uid + '-title'} tabindex="-1" bind:this={heading}>Scheda personaggio</h2>
  {#if failure}
    <p class="campaign-problem" role="alert">{failure}</p>
    <div class="campaign-actions"><button type="button" onclick={load}>Riprova</button></div>
  {:else if !sheet}
    <p class="campaign-muted" role="status">Apertura scheda…</p>
  {:else}
    <div class="companion-page" class:peril={down} class:general={activeTab === 'general'} class:down
      class:no-art={!portrait} style:--portrait-focus={focalPoint ? `${focalPoint[0]}% ${focalPoint[1]}%` : undefined} style:--companion-art={portrait ? `url("${encodeURI(portrait)}")` : undefined}>
      {#if portrait}
        <div class="body-art" aria-hidden="true" bind:this={bodyArt}><img src={portrait} width="480" height="640" alt="" fetchpriority="high"
          onerror={() => { portraitFailed = true; }} /></div>
        <div class="sheet-fade" aria-hidden="true"></div>
        {#if isOwner && sheet.status === 'active'}
          <button type="button" class="portrait-edit" aria-label="Modifica illustrazione" title="Modifica illustrazione"
            onclick={async () => { await showTab('profile'); illustrationShortcut++; }}><Pencil size={16} aria-hidden="true" /></button>
        {/if}
      {/if}
      {#if activeTab === 'general'}
        <div class="hero-extended" inert={collapsed} aria-hidden={collapsed}>
          {@render hero(false)}
          {#if lifeStatus && life}
            <LifeState status={lifeStatus} successes={life.successes} failures={life.failures}
              canInspect={!!vitals.view?.capabilities.recordDeathSave}
              oninspect={inspect} bind:heading={lifeHeading} />
            {#if vitals.view?.capabilities.correctDeathSaves && (life.state === 'dying' || life.state === 'stable')}
              <button type="button" class="shell-button shell-plain" onclick={() => { dialog = 'death-correction'; }}>Correggi tiri contro morte</button>
            {/if}
          {/if}
        </div>
        <div class="compact-threshold" bind:this={marker}></div>
      {/if}
      <div class="pinned" class:overlay={collapsed && activeTab === 'general'} class:art-above={artAboveHeader}>
        <div class="pinned-content" bind:this={bar}>
          {#if compact}{@render hero(true)}{/if}
          <div class="tab-shell" bind:this={tabsShell}>
            <div class="sheet-tabs" onscroll={updateTabEdge} role="tablist" aria-label="Sezioni della scheda" bind:this={tabStrip}>
              {#each tabs as tab, index (tab.id)}
                <button type="button" role="tab" id={uid + '-tab-' + tab.id}
                  aria-controls={uid + '-panel-' + tab.id} aria-selected={activeTab === tab.id}
                  tabindex={activeTab === tab.id ? 0 : -1}
                  onclick={() => void showTab(tab.id)} onkeydown={(event) => tabKey(event, index)}>{tab.name}</button>
              {/each}
            </div>
            {#if tabOverflows}
              <button type="button" class="tab-shift" onclick={shiftTabs} aria-label={tabAtEnd ? 'Mostra le prime sezioni' : 'Mostra altre sezioni'}>
                <Icon name={tabAtEnd ? 'chevron-left' : 'chevron-right'} size={18}/></button>
            {/if}
            <button type="button" class="effects-command" data-effects-trigger
              aria-haspopup="dialog" aria-expanded={effectsOpen} aria-label={`Effetti attivi, ${effectCount}`}
              title="Effetti attivi" onclick={(event) => { event.currentTarget.focus({preventScroll: true}); effectsOpen = true; }}>
              <Icon name="effects" size={23} />
              {#if effectCount}<span>{effectCount}</span>{/if}
            </button>
          </div>
        </div>
      </div>
      <div class="companion-sheet-content" bind:this={content}>
        <div class="sheet-window">
          <div class="sheet-paper">
            {#if sheet.mechanicsSuspended}
              <p class="campaign-problem" role="status">Meccaniche sospese durante la verifica delle origini nel Compendium.</p>
            {:else}
              <CharacterRestPanel {campaignId} {characterId} {revision} {combatRevision} {onUpdate} bind:view={restView}
              inspirationFull={runtime ? runtime.inspiration.available && runtime.inspiration.excess : undefined}
              onManageInspiration={runtime?.capabilities.assignInspiration || runtime?.capabilities.spendInspiration
                ? resume => {resumeRest = resume; dialog = 'inspiration';} : undefined}
                resources={runtime?.resources ?? []} sourceLabel={ref => referenceName(ref) ?? ref.entryId} />
              {#if runtimeProblem}<p class="campaign-problem" role="alert">{runtimeProblem}</p>
                <button type="button" class="shell-button" onclick={refreshRuntime}>Ricarica risorse</button>
              {/if}
              {#if vitals.problem}<p class="campaign-problem" role="alert">{vitals.problem}</p>{/if}
            {/if}
            {#each tabs as tab (tab.id)}
              <div role="tabpanel" class="runtime-panel" id={uid + '-panel-' + tab.id} aria-labelledby={uid + '-tab-' + tab.id}
                hidden={activeTab !== tab.id} tabindex="0">
                {#if visitedTabs[tab.id]}
                  {#if tab.id === 'general'}
                    <div class="general-primary">
                      <Stats {theme} metrics={stats.metrics} abilities={stats.abilities} savingThrows={stats.savingThrows} skills={stats.skills}
                        proficiency={stats.proficiency} passivePerception={stats.passivePerception} oninspect={inspect} />
                    </div>
                    <SecondarySections {favorites} groups={competences} oninspect={inspectFavorite} />
                    <div class="runtime-sheet-management">
                      {#if lifecycle}
                        <LifecycleControls {campaignId} {characterId} revision={sheet.revision} deathState={lifecycle.deathState}
                          advancement={lifecycle.advancement} status={sheet.status} {isDm} {isOwner} canAdvance={(level ?? 1) < 20}
                          mechanicsSuspended={sheet.mechanicsSuspended} canArchiveForCatalogReview={sheet.canArchiveForCatalogReview} {onUpdate} />
                        {#if isDm && lifecycle.advancement && sheet.status === 'active' && lifecycle.deathState === 'alive' && !sheet.mechanicsSuspended}
                          <LegacyPrintingOverrides {campaignId} {accountId} scope={{kind:'advancement', id:characterId, window:lifecycle.advancement.id}}
                            revision={sheet.revision} bind:openScope={printingPanelScope} {onUpdate} />
                        {/if}
                        {#if isOwner && lifecycle.advancement && sheet.status === 'active' && lifecycle.deathState === 'alive' && !sheet.mechanicsSuspended}
                          {#if catalogFailure}
                            <p class="campaign-problem" role="alert">{catalogFailure}</p>
                            <div class="campaign-actions"><button type="button" onclick={loadCatalog}>Ricarica le classi</button></div>
                          {/if}
                          <AdvancementBuilder {campaignId} {sheet} {catalog} {isOwner} {onUpdate} />
                        {/if}
                      {/if}
                      {#if isDm && sheet.status !== 'archived'}
                        <GameplayPolicyForm {campaignId} {characterId} {revision} {onUpdate} />
                      {/if}
                      {#if isDm && sheet.mode === 'transcription' && sheet.status === 'active' && lifecycle?.deathState === 'alive' && runtime && level}
                        <TranscribedHitDiceEditor {campaignId} {characterId} revision={sheet.revision} {level} {runtime} {onUpdate} />
                      {/if}
                      {#if sheet.history.length}
                        <details class="builder-card builder-details">
                          <summary>Storia della scheda</summary>
                          <ol class="builder-detail-list">
                            {#each sheet.history as event (event.revision)}
                              <li>
                                <strong>{historyLabel[event.action] ?? 'Scheda aggiornata'}</strong>
                                <span class="campaign-muted"><time datetime={event.createdAt}>{campaignDate.format(new Date(event.createdAt))}</time> · Revisione {event.revision}</span>
                              </li>
                            {/each}
                          </ol>
                        </details>
                      {/if}
                      <GameHistory {campaignId} {characterId} {revision} resources={runtime?.resources ?? []} />
                    </div>
                  {:else}
                    <RuntimeSheetPages page={tab.id} {illustrationShortcut} {campaignId} {characterId} {revision} {sheet} {portrait} {people} {isDm}
                      {isOwner} {onUpdate} {runtime} onCommand={issueRuntimeCommand} {rest} onRest={openRest} {restView} />
                  {/if}
                {/if}
              </div>
            {/each}
          </div>
        </div>
      </div>
    </div>
    {#if down}<div class="death-save-vignette" aria-hidden="true"></div>{/if}
    <SheetEffects {campaignId} {characterId} {revision} {combatRevision} {onUpdate} bind:count={effectCount} open={effectsOpen} onclose={() => { effectsOpen = false; }} />
    <RuntimeVitals {campaignId} {characterId} {revision} {onUpdate} healthOpen={dialog === 'hp'}
      deathOpen={dialog === 'death' || dialog === 'death-correction'} preferDeathCorrection={dialog === 'death-correction'} inspirationOpen={dialog === 'inspiration'} onClose={closeVitals}
      onVitals={(state) => { vitals = state; }} inspiration={runtime?.inspiration} canGrantResourceful={runtime?.canGrantResourceful}
      inspirationSource={referenceName(runtime?.inspiration.source)} inspirationCapabilities={runtime?.capabilities} onInspiration={issueRuntimeCommand} />
    {#if statDetail && stats.details[statDetail]}
      {@const entry = stats.details[statDetail]}
      <CompanionDialog title={entry.title} onclose={() => { statDetail = ''; }}>
        <dl class="companion-facts">
          {#each entry.facts as fact}<div><dt>{fact.label}</dt><dd>{fact.value}</dd></div>{/each}
        </dl>
      </CompanionDialog>
    {/if}
    {#if selectedResource}
      <CompanionDialog title={selectedResource.name} busy={writing} onclose={() => { resourceDetail = undefined; }}>
        <dl class="companion-facts">
          <div><dt>Disponibili</dt><dd aria-live="polite">{selectedResource.current} / {selectedResource.maximum}</dd></div>
          {#if selectedResource.recovery}<div><dt>Recupero</dt><dd>{selectedResource.recovery}</dd></div>{/if}
        </dl>
        <div class="pool-actions">
          {#if runtime?.capabilities.spendResource}
            <button type="button" class="shell-button" disabled={writing || runtimeLoading || !selectedResource.current}
              onclick={() => changeResource(selectedResource, 'spendResource')}>Consuma un dado</button>
          {/if}
          {#if runtime?.capabilities.recoverResource}
            <button type="button" class="shell-button" disabled={writing || runtimeLoading || selectedResource.current >= selectedResource.maximum}
              onclick={() => changeResource(selectedResource, 'recoverResource')}>Recupera un dado</button>
          {/if}
        </div>
        {#if detailProblem}<p class="campaign-problem" role="alert">{detailProblem}</p>{/if}
      </CompanionDialog>
    {/if}
    {#if favoriteDetail}
      <CompanionDialog title={favoriteDetail.name} busy={writing} onclose={closeFavorite}>
        {#if favoriteDetail.attackBonus || favoriteDetail.damage.length}
          <dl class="inv-facts">
            {#if favoriteDetail.attackBonus}<div><dt>A colpire</dt><dd>{favoriteDetail.attackBonus}</dd></div>{/if}
            {#if favoriteDetail.damage.length}<div><dt>Danni</dt><dd>{favoriteDetail.damage.map(part=>part.formula+' '+part.label).join(' · ')}</dd></div>{/if}
          </dl>
        {/if}
        {#if favoriteEntry}
          {#if favoriteEntry.description}<p class="reading-prose" lang={favoriteEntry.language}>{favoriteEntry.description}</p>{/if}
          <EntryFacts data={favoriteEntry.data} language={favoriteEntry.language} />
          <p class="source-note">{favoriteEntry.sourceName ?? favoriteEntry.packId} · {favoriteEntry.version} · Revisione {favoriteEntry.revision}</p>
        {/if}
        {#if detailProblem}<p class="campaign-problem" role="alert">{detailProblem}</p>{/if}
        {#if runtime?.capabilities.setFavorite}
          {@const id = favoriteDetail.id}
          <div class="favorite-detail-action">
            <button type="button" class="favorite-detail-toggle" onclick={() => changeFavorite(id)} disabled={writing || runtimeLoading}>
              <Icon name="inspiration" size={18} filled /> Rimuovi dagli Elementi offensivi</button>
          </div>
        {/if}
      </CompanionDialog>
    {/if}
  {/if}
</section>
