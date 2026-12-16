<script lang="ts">
  import { getContext, onDestroy, tick, untrack } from 'svelte';
  import { validateTextInput } from '../ui/text-input';
  import { api } from '../ui/api';
  import { campaignError, campaignPath, errorStatus } from './api';
  import type { Campaign, Character, People } from './api';
  import type { CharacterDraft } from './drafts';
  import { latestRequest } from './view';
  import CharacterDisclosures from '../game/CharacterDisclosures.svelte';
  import { profileDraftContext, type ProfileDraftStore } from '../game/profile-draft';
  import { builderError, createDraft, listDrafts, readBuilderCatalog, type DraftMode, type DraftSummary } from '../builder/api';
  import { draftModeLabel, type BuilderSession, type BuilderView } from '../builder/draft-session';
  import DraftEditor from '../builder/DraftEditor.svelte';
  import GuidedBuilderHeader from '../builder/GuidedBuilderHeader.svelte';
  import SheetWorkspace from '../builder/SheetWorkspace.svelte';
  import '../builder/builder.css';

  let { draft = $bindable(), session = $bindable(), campaign, people, revision, combatRevision = 0, builderAvailable, compendiumAvailable, preferActiveSheet = $bindable(true), onUpdate }: {
    draft: CharacterDraft;
    session: BuilderSession;
    campaign: Campaign;
    people: People;
    revision: number;
    combatRevision?: number;
    builderAvailable: boolean;
    compendiumAvailable: boolean;
    preferActiveSheet?: boolean;
    onUpdate: (clear?: boolean) => void;
  } = $props();
  const uid = $props.id();
  const profileDrafts = getContext<ProfileDraftStore | undefined>(profileDraftContext);
  let characters = $state<Character[] | null>(null);
  let drafts = $state<DraftSummary[] | null>(null);
  let adoptionId = $state<string | null>(null);
  let configured = $state<boolean | null>(null);
  let opening = $state<DraftMode | null>(null);
  let openingTitle = $state<HTMLHeadingElement>();
  let listHeading = $state<HTMLHeadingElement>();
  let adoptionHeading = $state<HTMLHeadingElement>();
  let archiveId = $state<string | null>(null);
  let confirmation = $state<HTMLButtonElement>();
  let loadingError = $state('');
  let builderLoadError = $state('');
  let problem = $state('');
  let notice = $state('');
  let disposed = false;
  const requests = latestRequest();
  const builderRequests = latestRequest();
  const path = $derived(`${campaignPath(campaign.id)}/characters`);
  const isDm = $derived(campaign.role === 'dm');
  const players = $derived(people.people.filter(person => person.role === 'player'));
  const pendingDrafts = $derived(drafts?.filter(entry => !entry.characterId) ?? []);
  const activeCharacter = $derived(people.activeCharacterId ?? characters?.find(character => character.accountId === people.viewerAccountId && character.status === 'active')?.id);
  const defaultCharacter = $derived(!isDm && preferActiveSheet && people.activeCharacterId
    ? characters?.find(character => character.id === people.activeCharacterId && character.sheetBacked
      && character.status === 'active' && character.accountId === people.viewerAccountId)
    : undefined);
  const view = $derived<BuilderView | null>(builderAvailable
    ? session.view ?? (defaultCharacter ? {type: 'sheet', id: defaultCharacter.id} : null)
    : null);
  let previouslyOpenedSheet = false;
  const displayStatus = {inactive: 'In preparazione', active: 'Attivo', archived: 'Archiviato'};

  $effect(() => {
    openingTitle?.focus();
  });

  $effect(() => {
    if (view?.type === 'sheet') previouslyOpenedSheet = true;
    if (!view && listHeading && previouslyOpenedSheet) {
      previouslyOpenedSheet = false;
      listHeading.focus();
    }
  });

  onDestroy(() => {
    disposed = true;
    requests.cancel();
    builderRequests.cancel();
  });

  async function load() {
    const request = requests.begin();
    loadingError = '';
    try {
      const available = await api<{characters: Character[]}>(path, {signal: request.signal});
      if (request.current()) {
        characters = available.characters;
        if (!characters.some(character => character.id === archiveId && character.status !== 'archived')) archiveId = null;
      }
    } catch (error) {
      if (request.current()) {
        characters = null;
        loadingError = campaignError(error, 'Impossibile caricare i personaggi.');
      }
    }
  }

  $effect(() => {
    void revision;
    untrack(() => void load());
  });

  async function loadBuilder() {
    const request = builderRequests.begin();
    builderLoadError = '';
    try {
      const [available, catalog] = await Promise.all([
        listDrafts(campaign.id, request.signal),
        readBuilderCatalog(campaign.id, {limit: 1}, request.signal),
      ]);
      if (!request.current()) return;
      drafts = available.drafts;
      configured = catalog.configured;
    } catch (error) {
      if (!request.current()) return;
      drafts = null;
      configured = null;
      builderLoadError = builderError(error, 'Impossibile caricare le bozze.');
    }
  }

  $effect(() => {
    void revision;
    if (builderAvailable) untrack(() => void loadBuilder());
    else {
      builderRequests.cancel();
      drafts = null;
      configured = null;
    }
  });

  function open(next: BuilderView) {
    profileDrafts?.clear();
    session.buffer = null;
    session.wizard = null;
    session.provisional = null;
    session.printingPanelScope = null;
    session.languagePanelScope = null;
    archiveId = null;
    adoptionId = null;
    notice = '';
    problem = '';
    session.view = next;
  }

  export function sheetReturnAction() {
    return view?.type === 'sheet' ? listView : undefined;
  }

  async function listView(unavailable = false) {
    profileDrafts?.clear();
    preferActiveSheet = false;
    session.view = null;
    session.buffer = null;
    session.wizard = null;
    session.provisional = null;
    session.printingPanelScope = null;
    session.languagePanelScope = null;
    problem = unavailable ? 'La bozza non è più disponibile.' : '';
    void load();
    if (builderAvailable) void loadBuilder();
    await tick();
    listHeading?.focus();
  }

  async function begin(mode: DraftMode, legacyCharacterId?: string) {
    if (!builderAvailable || isDm || opening !== null) return;
    opening = mode;
    problem = '';
    notice = '';
    if (mode === 'guided') open({type: 'opening-guided', legacyCharacterId});
    try {
      const next = await createDraft(campaign.id, mode, legacyCharacterId);
      if (disposed || !builderAvailable) return;
      open({type: 'draft', id: next.id, mode: next.mode});
      if (next.discardToken) session.provisional = {draftId: next.id, revision: next.revision, discardToken: next.discardToken};
    } catch (error) {
      if (disposed) return;
      if (mode === 'guided' && [401, 403, 404].includes(errorStatus(error) ?? 0)) {
        await listView(true);
      } else {
        problem = builderError(error, 'Non è stato possibile aprire una nuova bozza.');
      }
    } finally {
      if (!disposed) opening = null;
    }
  }

  async function showAdoption(character: Character) {
    archiveId = null;
    adoptionId = adoptionId === character.id ? null : character.id;
    await tick();
    if (adoptionId) adoptionHeading?.focus();
    else document.getElementById(`character-adopt-${character.id}`)?.focus();
  }

  const nameInput = $derived(validateTextInput(draft.name, 100, false));

  async function create(event: SubmitEvent) {
    event.preventDefault();
    if (draft.writing || !nameInput.value || nameInput.error || (isDm && !players.some(player => player.accountId === draft.owner))) return;
    draft.writing = true;
    problem = '';
    notice = '';
    try {
      await api<Character>(path, {method: 'POST', body: {name: nameInput.value, ...(isDm ? {accountId: draft.owner} : {})}});
      draft.name = '';
      draft.owner = '';
      if (disposed) return;
      notice = 'Personaggio creato. Puoi attivarlo dall’elenco.';
      onUpdate();
    } catch (error) {
      problem = campaignError(error, 'Il personaggio non è stato creato.');
    } finally {
      draft.writing = false;
    }
  }

  async function lifecycle(character: Character, operation: 'activate' | 'archive') {
    if (draft.writing) return;
    draft.writing = true;
    problem = '';
    notice = '';
    try {
      await api<Character>(`${path}/${character.id}/${operation}`, {method: 'POST', body: {}});
      if (disposed) return;
      characters = null;
      archiveId = null;
      onUpdate(true);
    } catch (error) {
      problem = operation === 'activate' && errorStatus(error) === 409
        ? 'C’è già un personaggio attivo per questo giocatore.'
        : campaignError(error, 'Impossibile aggiornare il personaggio.');
    } finally {
      draft.writing = false;
    }
  }

  async function showArchive(character: Character) {
    adoptionId = null;
    archiveId = character.id;
    await tick();
    confirmation?.focus();
  }

  async function cancelArchive(characterId: string) {
    archiveId = null;
    await tick();
    document.getElementById(`character-archive-${characterId}`)?.focus();
  }
</script>

{#if view?.type === 'opening-guided'}
  {@const legacyCharacterId = view.legacyCharacterId}
  <section class="builder-workspace builder-guided" aria-labelledby={uid + '-opening-builder'}
    data-pwa-update-blocked={opening ? '' : undefined} data-builder-writing={opening ? '' : undefined}>
    <GuidedBuilderHeader titleId={uid + '-opening-builder'} bind:heading={openingTitle}>
      {#snippet actions()}
        <button type="button" class="campaign-back" onclick={() => listView()} disabled={opening !== null}>
          <span aria-hidden="true">←</span> Torna ai personaggi
        </button>
      {/snippet}
    </GuidedBuilderHeader>
    {#if opening}
      <p class="campaign-muted" role="status">Apertura bozza…</p>
    {:else}
      {#if problem}<p class="campaign-problem" role="alert">{problem}</p>{/if}
      <div class="campaign-actions"><button type="button" onclick={() => begin('guided', legacyCharacterId)}>Riprova</button></div>
    {/if}
  </section>
{:else if view?.type === 'draft'}
  {#key view.id}
    <DraftEditor campaignId={campaign.id} draftId={view.id} mode={view.mode} accountId={people.viewerAccountId}
      activeCharacterId={activeCharacter} {isDm} bind:session {revision} {compendiumAvailable}
      onBack={listView} onOpenSheet={(id) => open({type: 'sheet', id})} onUpdate={onUpdate} />
  {/key}
{:else if view?.type === 'sheet'}
  {#key view.id}
    <SheetWorkspace rememberedTab={view.tab} onTab={tab=>{
      if(view?.type==='sheet') session.view={...view,tab};
    }} campaignId={campaign.id} characterId={view.id} accountId={people.viewerAccountId} {isDm} {revision} {combatRevision} {people}
      bind:printingPanelScope={session.printingPanelScope} onUpdate={onUpdate} />
  {/key}
{:else}
<div class="campaign-stack" data-pwa-update-blocked={archiveId !== null || opening !== null ? '' : undefined}
  data-builder-writing={opening === 'guided' ? '' : undefined}>
  {#if problem}<p class="campaign-problem" role="alert">{problem}</p>{/if}
  {#if notice}<p class="campaign-feedback" role="status">{notice}</p>{/if}
  <section class="campaign-panel" aria-labelledby="campaign-characters-title">
    <h3 id="campaign-characters-title" tabindex="-1" bind:this={listHeading}>{isDm ? 'Personaggi della campagna' : 'I tuoi personaggi'}</h3>
    {#if loadingError}
      <p class="campaign-problem" role="alert">{loadingError}</p>
      <button type="button" onclick={load}>Riprova</button>
    {:else if characters === null}
      <p class="campaign-muted" role="status">Caricamento personaggi…</p>
    {:else if characters.length === 0}
      <p class="campaign-muted">Non ci sono ancora personaggi.</p>
    {:else}
      <ul class="campaign-records">
        {#each characters as character (character.id)}
          {@const active = character.status === 'active'}
          {@const current = players.find(player => player.accountId === character.accountId)}
          {@const hasActive = current?.activeCharacterId != null}
          {@const expanded = archiveId === character.id || adoptionId === character.id}
          {@const pending = pendingDrafts.find(entry => entry.legacyCharacterId === character.id)}
          {@const canAdopt = builderAvailable && character.status !== 'archived' && !character.sheetBacked && !isDm}
          <li class="campaign-record">
            <div class="campaign-record-line campaign-action-line">
              <div>
                <strong>{character.name}</strong>
                <p class="campaign-muted">
                  <span class:campaign-feedback={active}>{displayStatus[character.status]}</span>
                  {#if isDm && current} · {current.accountName ?? current.displayName}{/if}
                </p>
              </div>
              {#if character.status !== 'archived' || (builderAvailable && character.sheetBacked)}
                <div class="campaign-actions">
                  {#if builderAvailable && character.sheetBacked}
                    <button type="button" class:campaign-primary={active} aria-label={`Apri scheda di ${character.name}`} onclick={() => open({type: 'sheet', id: character.id})}>Apri scheda</button>
                  {:else if canAdopt}
                    {#if pending}
                      <button type="button" class="campaign-primary" aria-label={`Riprendi bozza di ${character.name}`}
                        onclick={() => open({type: 'draft', id: pending.id, mode: pending.mode})}>Riprendi bozza</button>
                    {:else}
                      <button type="button" class="campaign-primary" id={`character-adopt-${character.id}`} aria-expanded={adoptionId === character.id}
                        disabled={opening !== null || archiveId !== null} onclick={() => showAdoption(character)}>Completa la scheda</button>
                    {/if}
                  {/if}
                  {#if character.status === 'inactive' && !hasActive && (!builderAvailable || configured === false)}
                    <button type="button" class="campaign-primary" aria-label={`Attiva ${character.name}`} disabled={draft.writing || expanded} onclick={() => lifecycle(character, 'activate')}>Attiva</button>
                  {/if}
                  {#if !character.sheetBacked && character.status !== 'archived' && (!builderAvailable || !active)}
                    <button type="button" id={`character-archive-${character.id}`} aria-label={`Archivia ${character.name}`} aria-expanded={archiveId === character.id} disabled={draft.writing || expanded} onclick={() => showArchive(character)}>Archivia</button>
                  {/if}
                </div>
              {/if}
            </div>
            {#if adoptionId === character.id && canAdopt}
              <div class="campaign-inline">
                <h4 tabindex="-1" bind:this={adoptionHeading}>Completa la scheda di {character.name}</h4>
                <p class="campaign-muted">{active ? 'Il personaggio rimane attivo durante la preparazione della scheda.' : 'La conferma della scheda mantiene l’identità di questo personaggio.'}</p>
                <div class="campaign-actions">
                  <button type="button" disabled={opening !== null} onclick={() => begin('guided', character.id)}>Creazione guidata</button>
                  <button type="button" disabled={opening !== null} onclick={() => begin('transcription', character.id)}>Trascrivi una scheda</button>
                  <button type="button" disabled={opening !== null} onclick={() => showAdoption(character)}>Annulla</button>
                </div>
              </div>
            {:else if archiveId === character.id && character.status !== 'archived'}
              <div class="campaign-inline">
                <p>Archiviare {character.name}?</p>
                <div class="campaign-actions">
                  <button type="button" class="campaign-danger" disabled={draft.writing} bind:this={confirmation} onclick={() => lifecycle(character, 'archive')}>Conferma archiviazione</button>
                  <button type="button" disabled={draft.writing} onclick={() => cancelArchive(character.id)}>Annulla</button>
                </div>
              </div>
            {/if}
            {#if !isDm && active && !character.sheetBacked && character.accountId === people.viewerAccountId}
              <CharacterDisclosures campaignId={campaign.id} characterId={character.id} {revision} {people} {onUpdate} />
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
  </section>

  {#if builderAvailable}
    {#if !isDm}
      <section class="campaign-panel builder-section" aria-labelledby="builder-new-title">
        <h3 id="builder-new-title">Nuova scheda</h3>
        <div class="builder-mode-select">
          <div class="builder-card">
            <h4>Creazione guidata</h4>
            <p class="campaign-muted">Scegli classe, origini e caratteristiche dai manuali della campagna.</p>
            <div class="campaign-actions"><button type="button" class="campaign-primary" disabled={opening !== null} onclick={() => begin('guided')}>Creazione guidata</button></div>
          </div>
          <div class="builder-card">
            <h4>Trascrizione</h4>
            <p class="campaign-muted">Riporta livello, PF, risorse e inventario di un personaggio che già giochi.</p>
            <div class="campaign-actions"><button type="button" disabled={opening !== null} onclick={() => begin('transcription')}>Trascrivi una scheda</button></div>
          </div>
        </div>
      </section>
    {/if}
    <section class="campaign-panel" aria-labelledby="builder-drafts-title">
      <h3 id="builder-drafts-title">{isDm ? 'Bozze dei giocatori' : 'Le tue bozze'}</h3>
      {#if builderLoadError}
        <p class="campaign-problem" role="alert">{builderLoadError}</p>
        <div class="campaign-actions"><button type="button" onclick={loadBuilder}>Riprova</button></div>
      {:else if drafts === null}
        <p class="campaign-muted" role="status">Caricamento bozze…</p>
      {:else if !pendingDrafts.length}
        <p class="campaign-muted">Nessuna bozza in preparazione.</p>
      {:else}
        <ul class="campaign-records">
          {#each pendingDrafts as entry (entry.id)}
            {@const owner = players.find(player => player.accountId === entry.accountId)}
            <li class="campaign-record campaign-record-line">
              <div>
                <strong>{entry.name || 'Bozza senza nome'}</strong>
                <p class="campaign-muted">{draftModeLabel[entry.mode]}{#if isDm && owner} · {owner.accountName ?? owner.displayName}{/if}</p>
              </div>
              <button type="button" aria-label={`${isDm ? 'Apri' : 'Riprendi'} bozza ${entry.name || draftModeLabel[entry.mode]}`}
                onclick={() => open({type: 'draft', id: entry.id, mode: entry.mode})}>{isDm ? 'Apri bozza' : 'Riprendi bozza'}</button>
            </li>
          {/each}
        </ul>
      {/if}
    </section>
  {/if}

  {#if !builderAvailable || configured === false}
  <section class="campaign-panel campaign-form-panel" aria-labelledby="new-character-title">
    <h3 id="new-character-title">Nuovo personaggio</h3>
    {#if isDm && players.length === 0}
      <p class="campaign-muted">Aggiungi almeno un giocatore alla campagna per assegnargli un personaggio.</p>
    {:else}
      <form class="campaign-form" onsubmit={create}>
        <label for="character-name">Nome del personaggio</label>
        <input id="character-name" bind:value={draft.name} required disabled={draft.writing}
          aria-invalid={Boolean(nameInput.error)} aria-describedby={nameInput.error ? 'character-name-error' : undefined} />
        {#if nameInput.error}<p id="character-name-error" class="campaign-problem" role="alert">{nameInput.error}</p>{/if}
        {#if isDm}
          <label for="character-owner">Giocatore</label>
          <select id="character-owner" bind:value={draft.owner} required disabled={draft.writing}>
            <option value="">Scegli un giocatore</option>
            {#each players as player (player.accountId)}
              <option value={player.accountId}>{player.accountName ?? player.displayName}</option>
            {/each}
          </select>
        {/if}
        <button type="submit" class="campaign-primary" disabled={draft.writing || !nameInput.value || Boolean(nameInput.error) || (isDm && !players.some(player => player.accountId === draft.owner))}>Crea personaggio</button>
      </form>
    {/if}
  </section>
  {/if}
</div>
{/if}
