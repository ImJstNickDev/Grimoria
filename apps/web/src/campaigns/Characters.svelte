<script lang="ts">
  import { onDestroy, tick, untrack } from 'svelte';
  import { validateTextInput } from '../ui/text-input';
  import { api } from '../ui/api';
  import { campaignError, campaignPath, errorStatus } from './api';
  import type { Campaign, Character, People } from './api';
  import type { CharacterDraft } from './drafts';
  import { latestRequest, revealTargets } from './view';

  let { draft = $bindable(), campaign, people, revision, onUpdate }: {
    draft: CharacterDraft;
    campaign: Campaign;
    people: People;
    revision: number;
    onUpdate: (clear?: boolean) => void;
  } = $props();
  let characters = $state<Character[] | null>(null);
  let editingReveal = $state<string | null>(null);
  let audience = $state<'character' | 'campaign'>('character');
  let target = $state('');
  let archiveId = $state<string | null>(null);
  let confirmation = $state<HTMLButtonElement>();
  let revealSelect = $state<HTMLSelectElement>();
  let loadingError = $state('');
  let problem = $state('');
  let notice = $state('');
  let disposed = false;
  const requests = latestRequest();
  const path = $derived(`${campaignPath(campaign.id)}/characters`);
  const isDm = $derived(campaign.role === 'dm');
  const players = $derived(people.people.filter(person => person.role === 'player'));
  const displayStatus = {inactive: 'In preparazione', active: 'Attivo', archived: 'Archiviato'};

  onDestroy(() => {
    disposed = true;
    requests.cancel();
  });

  async function load() {
    const request = requests.begin();
    characters = null;
    loadingError = '';
    try {
      const available = await api<{characters: Character[]}>(path, {signal: request.signal});
      if (request.current()) {
        characters = available.characters;
        if (!characters.some(character => character.id === archiveId && character.status !== 'archived')) archiveId = null;
        if (!characters.some(character => character.id === editingReveal && character.status === 'active')) editingReveal = null;
      }
    } catch (error) {
      if (request.current()) loadingError = campaignError(error, 'Impossibile caricare i personaggi.');
    }
  }

  $effect(() => {
    void revision;
    untrack(() => void load());
  });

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
      editingReveal = null;
      onUpdate(true);
    } catch (error) {
      problem = operation === 'activate' && errorStatus(error) === 409
        ? 'C’è già un personaggio attivo per questo giocatore.'
        : campaignError(error, 'Impossibile aggiornare il personaggio.');
    } finally {
      draft.writing = false;
    }
  }

  async function showReveal(character: Character) {
    archiveId = null;
    editingReveal = character.id;
    audience = revealTargets(people.people, character.accountId).length > 0 ? 'character' : 'campaign';
    target = '';
    await tick();
    revealSelect?.focus();
  }

  async function showArchive(character: Character) {
    editingReveal = null;
    archiveId = character.id;
    await tick();
    confirmation?.focus();
  }

  async function cancelAction(characterId: string, operation: 'archive' | 'reveal') {
    archiveId = null;
    editingReveal = null;
    await tick();
    document.getElementById(`character-${operation}-${characterId}`)?.focus();
  }

  async function reveal(event: SubmitEvent, character: Character) {
    event.preventDefault();
    if (draft.writing || character.status !== 'active') return;
    const body = audience === 'character' ? {audience, targetId: target} : {audience};
    if (audience === 'character' && !revealTargets(people.people, character.accountId).some(person => person.id === target)) return;
    draft.writing = true;
    problem = '';
    notice = '';
    try {
      await api(`${path}/${character.id}/reveal`, {method: 'POST', body});
      if (disposed) return;
      editingReveal = null;
      target = '';
      notice = 'Nome rivelato.';
      onUpdate();
    } catch (error) {
      problem = errorStatus(error) === 404
        ? 'Il personaggio o il destinatario non è più attivo. Aggiorna la scelta.'
        : campaignError(error, 'Non è stato possibile rivelare il nome.');
      if (!disposed) onUpdate();
    } finally {
      draft.writing = false;
    }
  }
</script>

<div class="campaign-stack" data-pwa-update-blocked={editingReveal !== null || archiveId !== null ? '' : undefined}>
  {#if problem}<p class="campaign-problem" role="alert">{problem}</p>{/if}
  {#if notice}<p class="campaign-feedback" role="status">{notice}</p>{/if}
  <section class="campaign-panel" aria-labelledby="campaign-characters-title">
    <h3 id="campaign-characters-title">{isDm ? 'Personaggi della campagna' : 'I tuoi personaggi'}</h3>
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
          {@const targets = revealTargets(people.people, character.accountId)}
          {@const current = players.find(player => player.accountId === character.accountId)}
          {@const hasActive = current?.activeCharacterId != null}
          {@const expanded = archiveId === character.id || editingReveal === character.id}
          <li class="campaign-record">
            <div class="campaign-record-line campaign-action-line">
              <div>
                <strong>{character.name}</strong>
                <p class="campaign-muted">
                  <span class:campaign-feedback={active}>{displayStatus[character.status]}</span>
                  {#if isDm && current} · {current.accountName ?? current.displayName}{/if}
                </p>
              </div>
              {#if character.status !== 'archived'}
                <div class="campaign-actions">
                  {#if active}
                    <button type="button" id={`character-reveal-${character.id}`} aria-label={`Rivela nome di ${character.name}`} aria-expanded={editingReveal === character.id} disabled={draft.writing || expanded} onclick={() => showReveal(character)}>Rivela nome</button>
                  {:else if !hasActive}
                    <button type="button" class="campaign-primary" aria-label={`Attiva ${character.name}`} disabled={draft.writing || expanded} onclick={() => lifecycle(character, 'activate')}>Attiva</button>
                  {/if}
                  <button type="button" id={`character-archive-${character.id}`} aria-label={`Archivia ${character.name}`} aria-expanded={archiveId === character.id} disabled={draft.writing || expanded} onclick={() => showArchive(character)}>Archivia</button>
                </div>
              {/if}
            </div>
            {#if archiveId === character.id && character.status !== 'archived'}
              <div class="campaign-inline">
                <p>Archiviare {character.name}?</p>
                <div class="campaign-actions">
                  <button type="button" class="campaign-danger" disabled={draft.writing} bind:this={confirmation} onclick={() => lifecycle(character, 'archive')}>Conferma archiviazione</button>
                  <button type="button" disabled={draft.writing} onclick={() => cancelAction(character.id, 'archive')}>Annulla</button>
                </div>
              </div>
            {:else if editingReveal === character.id && active}
              <form class="campaign-form campaign-inline" onsubmit={(event) => reveal(event, character)}>
                <label for="reveal-audience">A chi vuoi rivelare «{character.name}»?</label>
                <select id="reveal-audience" bind:this={revealSelect} bind:value={audience} disabled={draft.writing}>
                  <option value="character" disabled={targets.length === 0}>Un personaggio</option>
                  <option value="campaign">Tutta la campagna</option>
                </select>
                {#if audience === 'character'}
                  <label for="reveal-recipient">Destinatario</label>
                  <select id="reveal-recipient" bind:value={target} disabled={draft.writing} required>
                    <option value="">Scegli un personaggio</option>
                    {#each targets as recipient (recipient.id)}
                      <option value={recipient.id}>{recipient.label}</option>
                    {/each}
                  </select>
                {/if}
                <div class="campaign-actions">
                  <button type="submit" class="campaign-primary" disabled={draft.writing || (audience === 'character' && !targets.some(recipient => recipient.id === target))}>Conferma rivelazione</button>
                  <button type="button" disabled={draft.writing} onclick={() => cancelAction(character.id, 'reveal')}>Annulla</button>
                </div>
              </form>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
  </section>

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
</div>
