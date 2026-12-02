<script lang="ts">
  import { getContext, onDestroy, tick, untrack } from 'svelte';
  import { campaignDate, campaignPath, type People } from '../campaigns/api';
  import { latestRequest } from '../campaigns/view';
  import { readEntry, type CatalogDetail } from '../catalog/api';
  import CharacterDisclosures from '../game/CharacterDisclosures.svelte';
  import CharacterProfileEditor from '../game/CharacterProfileEditor.svelte';
  import GameHistory from '../game/GameHistory.svelte';
  import GameplayPolicyForm from '../game/GameplayPolicyForm.svelte';
  import HitPoints from '../game/HitPoints.svelte';
  import { profileDraftContext, type ProfileDraftStore } from '../game/profile-draft';
  import { api } from '../ui/api';
  import {
    builderError, catalogName, readCatalogKinds, readSheet, referenceKey, type CatalogOption, type EntryRef, type Sheet, type SheetReference,
  } from './api';
  import AdvancementBuilder from './AdvancementBuilder.svelte';
  import CharacterProfile from './CharacterProfile.svelte';
  import LifecycleControls from './LifecycleControls.svelte';
  import MigrationControls from './MigrationControls.svelte';
  import RulesSummary from './RulesSummary.svelte';
  import SheetEntryDetails from './SheetEntryDetails.svelte';
  import SheetState from './SheetState.svelte';
  import { draftModeLabel } from './draft-session';
  import { followViewport, visibleViewport } from './overlays/tooltip-position';
  import './builder.css';
  import './game-sheet.css';

  let {campaignId, characterId, accountId, isDm, revision, people, onBack, onUpdate}: {
    campaignId: string;
    characterId: string;
    accountId: string;
    isDm: boolean;
    revision: number;
    people: People;
    onBack: () => void;
    onUpdate: (clear?: boolean) => void;
  } = $props();
  const uid = $props.id();
  const sheetRequests = latestRequest();
  const catalogRequests = latestRequest();
  const entryRequests = latestRequest();
  const portraitRequests = latestRequest();
  const profileDrafts = getContext<ProfileDraftStore | undefined>(profileDraftContext);
  const tabs = [
    {id: 'general', name: 'Generale'}, {id: 'actions', name: 'Azioni'}, {id: 'magic', name: 'Magia'},
    {id: 'inventory', name: 'Inventario'}, {id: 'features', name: 'Privilegi'}, {id: 'profile', name: 'Profilo'},
  ] as const;
  type Tab = typeof tabs[number]['id'];
  const initialTab: Tab = untrack(() => profileDrafts?.has(characterId) ? 'profile' : 'general');
  let activeTab = $state<Tab>(initialTab);
  let visitedTabs = $state<Partial<Record<Tab, true>>>({[initialTab]: true});
  let sheet = $state<Sheet | null>(null);
  let catalog = $state<CatalogOption[]>([]);
  let entry = $state<CatalogDetail | null>(null);
  let retainedPortrait = $state<string | null>(null);
  let selected = $state<SheetReference | null>(null);
  let opener: HTMLButtonElement | null = null;
  let failure = $state('');
  let catalogFailure = $state('');
  let entryFailure = $state('');
  let workspace = $state<HTMLElement>();
  let heading = $state<HTMLHeadingElement>();
  let header = $state<HTMLElement>();
  let stickyHeight = $state(0);
  let focused = false;
  const level = $derived(sheet?.state.level ?? sheet?.evaluation?.levels?.length ?? sheet?.build.classes?.length);
  const isOwner = $derived(!isDm && accountId === sheet?.accountId);
  const lifecycle = $derived(sheet?.lifecycle);
  const values = $derived(sheet?.evaluation?.stats?.values);
  const armor = $derived(sheet?.evaluation?.armorClassPolicy
    ? sheet.evaluation.armorClassPolicy.appliedValue : values?.['armor.class']?.value);
  const initiative = $derived(values?.initiative?.value);
  const speed = $derived(values?.['movement.walk']?.value);
  const effects = $derived(sheet?.state.effects?.map(effect => effect.name.trim()
    || (effect.reference ? catalogName(effect.reference, [], sheet?.references) : 'Effetto')));
  const activePortrait = $derived(people.people.find(person => person.activeCharacterId === characterId)?.characterIllustrationUrl);
  const canReadRetainedPortrait = $derived(Boolean(sheet && sheet.status !== 'active' && (isOwner || isDm)));
  const portrait = $derived(sheet?.status === 'active' ? activePortrait : retainedPortrait);
  const referenceMap = $derived(new Map(sheet?.references.map(pin => [referenceKey(pin), pin])));
  const statusLabel = {active: 'Attivo', inactive: 'In preparazione', archived: 'Archiviato'};
  const sizeLabels: Record<string, string> = {
    tiny: 'Minuscola', small: 'Piccola', medium: 'Media', large: 'Grande', huge: 'Enorme', gargantuan: 'Mastodontica',
  };
  const historyLabel: Record<string, string> = {
    activated: 'Scheda attivata',
    'character.death.declare': 'Esito di morte registrato',
    'character.death.reverse': 'Esito di morte revocato',
    'character.death.finalize': 'Morte confermata, scheda archiviata',
    'character.advancement.unlock': 'Avanzamento sbloccato',
    'character.advancement.complete': 'Avanzamento completato',
    packMigrated: 'Riferimenti al Compendium aggiornati',
  };

  function pinKind(pin: SheetReference) {
    return pin.kind ?? pin.entryId.split('.')[0];
  }

  const references = $derived.by(() => {
    const group = {actions: [] as SheetReference[], magic: [] as SheetReference[],
      inventory: [] as SheetReference[], features: [] as SheetReference[], other: [] as SheetReference[]};
    for (const pin of sheet?.references ?? []) {
      const kind = pinKind(pin);
      if (kind === 'spell') group.magic.push(pin);
      else if (['feature', 'trait', 'feat', 'option'].includes(kind)) group.features.push(pin);
      else if (kind === 'action') group.actions.push(pin);
      else if (['item', 'equipment', 'weapon', 'armor', 'shield', 'magic-item', 'currency'].includes(kind)) {
        group.inventory.push(pin);
        if (kind === 'weapon') group.actions.push(pin);
      } else group.other.push(pin);
    }
    return group;
  });
  const subclasses = $derived((sheet?.references ?? []).filter(pin => pinKind(pin) === 'subclass'));
  const lineages = $derived((sheet?.references ?? []).filter(pin => pinKind(pin) === 'lineage'));
  const sizes = $derived((sheet?.evaluation?.speciesSizes ?? []).map(size => sizeLabels[size]).filter(Boolean));
  const classRows = $derived.by(() => {
    const evaluated = sheet?.evaluation?.classLevels;
    if (evaluated?.length) return evaluated;
    const rows = new Map<string, {class: EntryRef; level: number}>();
    for (const reference of sheet?.build.classes ?? []) {
      const key = referenceKey(reference);
      const row = rows.get(key);
      rows.set(key, {class: reference, level: (row?.level ?? 0) + 1});
    }
    return [...rows.values()];
  });

  async function load() {
    const request = sheetRequests.begin();
    failure = '';
    entryRequests.cancel();
    entry = null;
    try {
      const next = await readSheet(campaignId, characterId, request.signal);
      if (!request.current()) return;
      sheet = next;
      if (selected) {
        const key = referenceKey(selected);
        const pin = next.references.find(candidate => referenceKey(candidate) === key);
        if (pin) void openEntry(pin);
        else void closeEntry();
      }
    } catch (error) {
      if (!request.current()) return;
      sheet = null;
      selected = null;
      opener = null;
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
    retainedPortrait = null;
    const campaign = campaignPath(campaignId);
    try {
      const result = await api<{url: string | null}>(`${campaign}/characters/${encodeURIComponent(characterId)}/illustration`,
        {signal: request.signal});
      if (request.current() && result.url?.startsWith(`/api/v1${campaign}/people/illustrations/`)) retainedPortrait = result.url;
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
    if (visitedTabs.profile && canReadRetainedPortrait) untrack(() => void loadRetainedPortrait());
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

  $effect(() => {
    const target = header;
    if (!target) return;
    function measure() {
      if (!target) return;
      const height = target.getBoundingClientRect().height;
      const footer = Number.parseFloat(getComputedStyle(target).getPropertyValue('--campaign-footer-space')) || 0;
      const available = visibleViewport().height - footer;
      stickyHeight = height < available * 0.45 ? height : 0;
    }
    const observer = new ResizeObserver(measure);
    observer.observe(target);
    const stop = followViewport(measure, false);
    measure();
    return () => { observer.disconnect(); stop(); };
  });

  async function openEntry(pin: SheetReference, trigger?: HTMLButtonElement) {
    const request = entryRequests.begin();
    if (trigger) opener = trigger;
    selected = pin;
    entry = null;
    entryFailure = '';
    try {
      const detail = await readEntry(campaignId, pin, undefined, request.signal);
      if (!request.current()) return;
      if (detail.id !== pin.entryId || detail.releaseId !== pin.releaseId || detail.revision !== pin.revision
        || detail.packId !== pin.packId || detail.version !== pin.packVersion) {
        entryFailure = 'La revisione fissata sulla scheda non è disponibile.';
        return;
      }
      entry = detail;
    } catch (error) {
      if (request.current()) entryFailure = builderError(error, 'La voce del Compendium non è disponibile.');
    }
  }

  async function closeEntry() {
    entryRequests.cancel();
    const button = opener;
    opener = null;
    selected = null;
    entry = null;
    await tick();
    if (button?.isConnected && !button.closest('[hidden]')) button.focus({preventScroll: true});
    else document.getElementById(uid + '-tab-' + activeTab)?.focus({preventScroll: true});
  }

  function showTab(tab: Tab) {
    activeTab = tab;
    visitedTabs[tab] = true;
  }

  function tabKey(event: KeyboardEvent, index: number) {
    const next = event.key === 'Home' ? 0
      : event.key === 'End' ? tabs.length - 1
      : event.key === 'ArrowRight' ? (index + 1) % tabs.length
      : event.key === 'ArrowLeft' ? (index - 1 + tabs.length) % tabs.length : null;
    if (next === null) return;
    event.preventDefault();
    const id = tabs[next].id;
    showTab(id);
    document.getElementById(uid + '-tab-' + id)?.focus();
  }

  function leave() {
    if (workspace?.querySelector('[data-builder-writing], [data-pwa-update-blocked] [aria-busy="true"]')) return;
    if (workspace?.querySelector('[data-pwa-update-blocked]') && !window.confirm('Vuoi tornare all’elenco e scartare le modifiche non salvate?')) return;
    onBack();
  }

  onDestroy(() => {
    sheetRequests.cancel();
    catalogRequests.cancel();
    entryRequests.cancel();
  });
</script>

{#snippet readPin(pin: SheetReference, label?: string)}
  <button type="button" class="builder-details-trigger game-sheet-reference" aria-haspopup="dialog"
    aria-label={`Consulta ${pin.name ?? 'voce del Compendium'}, revisione ${pin.revision}`}
    onclick={(event) => openEntry(pin, event.currentTarget)}>{label ?? pin.name ?? 'Voce del Compendium'}</button>
{/snippet}

{#snippet readReference(reference: EntryRef)}
  {@const pin = referenceMap.get(referenceKey(reference))}
  {#if pin}{@render readPin(pin)}{:else}<span class="campaign-muted">Non disponibile</span>{/if}
{/snippet}

{#snippet referenceList(pins: SheetReference[], title: string)}
  {#if pins.length}
    <section class="builder-card">
      <h4>{title}</h4>
      <ul class="campaign-records game-sheet-reference-list">
        {#each pins as pin (referenceKey(pin))}
          <li class="campaign-record">
            {@render readPin(pin)}
            <p class="campaign-muted">{pin.sourceName ?? pin.packId} · {pin.packVersion} · Revisione {pin.revision}</p>
          </li>
        {/each}
      </ul>
    </section>
  {/if}
{/snippet}

<section class="builder-workspace game-sheet" aria-labelledby={uid + '-title'} bind:this={workspace}
  style:--sheet-sticky-height={`${stickyHeight}px`}>
  <button type="button" class="campaign-back" onclick={leave}><span aria-hidden="true">←</span> Tutti i personaggi</button>
  <header class="game-sheet-header" class:game-sheet-sticky={stickyHeight > 0} bind:this={header}>
    <div class="game-sheet-identity">
      <h3 id={uid + '-title'} class="game-sheet-title" tabindex="-1" bind:this={heading}>{sheet?.name ?? 'Scheda personaggio'}</h3>
      {#if sheet}
        <p class="campaign-muted">
          <span class:campaign-feedback={sheet.status === 'active'}>{statusLabel[sheet.status]}</span>
          {#if level} · Livello {level}{/if} · {draftModeLabel[sheet.mode]}
        </p>
      {/if}
    </div>
    {#if sheet}
      <div class="game-sheet-quick" aria-label="Dati di gioco" role="group">
        <HitPoints {campaignId} {characterId} {revision} onUpdate={onUpdate} />
        <dl class="game-sheet-metrics">
          <div><dt><abbr title="Classe Armatura">CA</abbr></dt><dd class:game-sheet-unavailable={armor == null}>{armor ?? 'Non disponibile'}</dd></div>
          <div><dt>Iniziativa</dt><dd class:game-sheet-unavailable={initiative == null}>{initiative == null ? 'Non disponibile' : initiative < 0 ? initiative : `+${initiative}`}</dd></div>
          <div><dt>Velocità</dt><dd class:game-sheet-unavailable={speed == null}>{speed == null ? 'Non disponibile' : `${speed} piedi`}</dd></div>
          <div class="game-sheet-effects"><dt>Effetti attivi</dt>
            <dd class:game-sheet-unavailable={!effects} title={effects?.join(', ')}>{effects ? effects.join(', ') || 'Nessuno' : 'Non disponibili'}</dd></div>
        </dl>
      </div>
    {/if}
  </header>

  {#if failure}
    <p class="campaign-problem" role="alert">{failure}</p>
    <div class="campaign-actions"><button type="button" onclick={load}>Riprova</button></div>
  {:else if !sheet}
    <p class="campaign-muted" role="status">Apertura scheda…</p>
  {:else}
    <div class="game-sheet-tabs" role="tablist" aria-label="Sezioni della scheda">
      {#each tabs as tab, index (tab.id)}
        <button type="button" role="tab" id={uid + '-tab-' + tab.id}
          aria-controls={uid + '-panel-' + tab.id} aria-selected={activeTab === tab.id}
          tabindex={activeTab === tab.id ? 0 : -1}
          onclick={() => showTab(tab.id)} onkeydown={(event) => tabKey(event, index)}>{tab.name}</button>
      {/each}
    </div>
    {#each tabs as tab (tab.id)}
      <div role="tabpanel" class="game-sheet-panel" id={uid + '-panel-' + tab.id} aria-labelledby={uid + '-tab-' + tab.id}
        hidden={activeTab !== tab.id} tabindex="0">
        {#if visitedTabs[tab.id]}
          {#if tab.id === 'general'}
            <div class="builder-sheet-grid">
              <section class="builder-card">
                <h4>Origini e livelli</h4>
                <dl class="game-sheet-origins">
                  <div><dt>Classe</dt><dd>
                    {#each classRows as row (referenceKey(row.class))}
                      {@const pin = referenceMap.get(referenceKey(row.class))}
                      {#if pin}{@render readPin(pin, `${pin.name ?? 'Classe'} · livello ${row.level}`)}{/if}
                    {:else}<span class="campaign-muted">Non disponibile</span>
                    {/each}
                    {#if classRows.length && !classRows.some(row => referenceMap.has(referenceKey(row.class)))}
                      <span class="campaign-muted">Non disponibile</span>
                    {/if}
                  </dd></div>
                  {#if subclasses.length}
                    <div><dt>Sottoclasse</dt><dd>{#each subclasses as pin (referenceKey(pin))}{@render readPin(pin)}{/each}</dd></div>
                  {/if}
                  <div><dt>Specie</dt><dd>{#if sheet.build.species}{@render readReference(sheet.build.species)}{:else}Non disponibile{/if}</dd></div>
                  {#if lineages.length}
                    <div><dt>Lignaggio</dt><dd>{#each lineages as pin (referenceKey(pin))}{@render readPin(pin)}{/each}</dd></div>
                  {/if}
                  <div><dt>Background</dt><dd>{#if sheet.build.background}{@render readReference(sheet.build.background)}{:else}Non disponibile{/if}</dd></div>
                  <div><dt>{sizes.length > 1 ? 'Taglie previste' : 'Taglia'}</dt><dd>{sizes.join(', ') || 'Non disponibile'}</dd></div>
                </dl>
              </section>
              {#if sheet.evaluation}
                <section class="builder-card" aria-label="Valori della scheda">
                  <h4>Caratteristiche e calcoli</h4>
                  <RulesSummary evaluation={sheet.evaluation} references={sheet.references} showIssues={false} showClassLevels={false} showHitPoints={false} />
                </section>
              {:else if !sheet.state.abilityScores}
                <section class="builder-card">
                  <h4>Caratteristiche</h4>
                  <p class="campaign-muted">Punteggi e competenze non disponibili.</p>
                </section>
              {/if}
              <SheetState {campaignId} {sheet} {isDm} section="general" />
            </div>

            {#if lifecycle}
              <LifecycleControls {campaignId} {characterId} revision={sheet.revision} deathState={lifecycle.deathState}
                advancement={lifecycle.advancement} status={sheet.status} {isDm} {isOwner} canAdvance={(level ?? 1) < 20} {onUpdate} />
              {#if isOwner && lifecycle.advancement && sheet.status === 'active' && lifecycle.deathState === 'alive'}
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
            <GameHistory {campaignId} {characterId} {revision} />
          {:else if tab.id === 'actions'}
            <section class="builder-card">
              <h4>Azioni al tavolo</h4>
              <p class="campaign-muted">Le azioni si risolvono al tavolo. Attacchi e turni interattivi non sono ancora disponibili.</p>
            </section>
            <div class="builder-sheet-grid">
              {@render referenceList(references.actions, 'Azioni e armi consultabili')}
              {#if sheet.evaluation?.stats?.weaponMasteries?.length}
                <section class="builder-card">
                  <h4>Maestria delle armi</h4>
                  <ul class="builder-detail-list">
                    {#each sheet.evaluation.stats.weaponMasteries as mastery (`${referenceKey(mastery.entry)}/${referenceKey(mastery.mastery)}`)}
                      <li>{@render readReference(mastery.entry)} · {@render readReference(mastery.mastery)}</li>
                    {/each}
                  </ul>
                </section>
              {/if}
            </div>
          {:else if tab.id === 'magic'}
            <div class="builder-sheet-grid">
              <section class="builder-card">
                <h4>Incantesimi</h4>
                <p class="campaign-muted">Lancio e preparazione si gestiscono al tavolo.</p>
                {#if !references.magic.length}<p class="campaign-muted">Nessun incantesimo collegato alla scheda.</p>{/if}
                {#if sheet.evaluation?.alwaysPreparedSpells?.length}
                  <h5>Sempre preparati</h5>
                  <ul class="builder-detail-list">
                    {#each sheet.evaluation.alwaysPreparedSpells as spell}
                      {@const pin = referenceMap.get(referenceKey(spell.entry))}
                      {#if pin}<li>{pin.name ?? 'Incantesimo'}{#if spell.className} · {spell.className}{/if}</li>{/if}
                    {/each}
                  </ul>
                {/if}
              </section>
              <SheetState {campaignId} {sheet} {isDm} section="magic" />
            </div>
            {@render referenceList(references.magic, 'Riferimenti di magia')}
          {:else if tab.id === 'inventory'}
            <div class="builder-sheet-grid">
              <SheetState {campaignId} {sheet} {isDm} section="inventory" />
              <section class="builder-card">
                <h4>Equipaggiamento registrato</h4>
                {#if sheet.build.equipped?.length}
                  <ul class="builder-detail-list">
                    {#each sheet.build.equipped as reference (referenceKey(reference))}
                      <li>{@render readReference(reference)}</li>
                    {/each}
                  </ul>
                {:else}
                  <p class="campaign-muted">Nessun equipaggiamento indicato sulla scheda.</p>
                {/if}
                <p class="campaign-muted">L’uso dei beni e i cambi d’equipaggiamento si gestiscono al tavolo.</p>
              </section>
            </div>
            {@render referenceList(references.inventory, 'Riferimenti dei beni')}
          {:else if tab.id === 'features'}
            <div class="builder-sheet-grid">
              {@render referenceList(references.features, 'Talenti, tratti e privilegi')}
              {@render referenceList(references.other, 'Altri riferimenti al Compendium')}
            </div>
            {#if !references.features.length}<p class="campaign-muted">Nessun talento, tratto o privilegio collegato.</p>{/if}
            {#if isDm}
              <MigrationControls {campaignId} {characterId} revision={sheet.revision} references={sheet.references} {isDm} {onUpdate} />
            {/if}
          {:else}
            {#if portrait}
              <img class="game-sheet-portrait" src={portrait} alt={`Illustrazione di ${sheet.name}`} />
            {/if}
            {#if sheet.build.profile}
              <CharacterProfile profile={sheet.build.profile} />
            {:else}
              <p class="campaign-muted">Il profilo del personaggio è ancora vuoto.</p>
            {/if}
            {#if isDm || (isOwner && sheet.status === 'active')}
              <CharacterProfileEditor {campaignId} {characterId} {revision} {onUpdate} />
            {/if}
            {#if isOwner && sheet.status === 'active'}
              <CharacterDisclosures {campaignId} {characterId} {revision} {people} {onUpdate} />
            {/if}
          {/if}
        {/if}
      </div>
    {/each}
    {#if selected}
      <SheetEntryDetails pin={selected} {entry} failure={entryFailure} onClose={closeEntry}
        onRetry={() => { if (selected) void openEntry(selected); }} />
    {/if}
  {/if}
</section>
