<script lang="ts">
  import { onDestroy, tick, untrack } from 'svelte';
  import { validateTextInput } from '../ui/text-input';
  import { api } from '../ui/api';
  import { campaignError, campaignPath, errorStatus, roleLabel } from './api';
  import type { Campaign, Identity, Member, People } from './api';
  import type { IdentityDraft } from './drafts';
  import { latestRequest } from './view';

  let { draft = $bindable(), campaign, people, revision, onUpdate }: {
    draft: IdentityDraft;
    campaign: Campaign;
    people: People;
    revision: number;
    onUpdate: () => void;
  } = $props();
  let members = $state<Member[] | null>(null);
  let identity = $state<Identity | null>(null);
  let selected = $state<string | null>(null);
  let confirmRemove = $state<HTMLButtonElement>();
  let loadError = $state('');
  let problem = $state('');
  let result = $state('');
  const path = $derived(campaignPath(campaign.id));
  const isDm = $derived(campaign.role === 'dm');
  const canRemove = $derived(campaign.capabilities.revokeMembers);
  const aliasInput = $derived(validateTextInput(draft.alias ?? '', 100, false));
  const invalidAlias = $derived(draft.mode === 'alias' && (!aliasInput.value || Boolean(aliasInput.error)));
  const dirty = $derived(identity !== null && (draft.mode !== identity.mode || draft.alias !== identity.alias));
  const requests = latestRequest();
  let disposed = false;

  onDestroy(() => {
    disposed = true;
    requests.cancel();
  });

  async function load() {
    const request = requests.begin();
    loadError = '';
    try {
      if (canRemove) {
        members = null;
        const authorized = await api<{members: Member[]}>(`${path}/members`, {signal: request.signal});
        if (request.current()) {
          members = authorized.members;
          if (!members.some(member => member.accountId === selected)) selected = null;
        }
      } else if (!isDm) {
        const authorized = await api<Identity>(`${path}/identity`, {signal: request.signal});
        if (request.current()) {
          identity = authorized;
          if (!draft.dirty) {
            draft.mode = identity.mode;
            draft.alias = identity.alias;
          }
        }
      }
    } catch (error) {
      if (request.current()) {
        identity = null;
        loadError = campaignError(error, 'Impossibile aggiornare i dati dei partecipanti.');
      }
    }
  }

  $effect(() => {
    void revision;
    untrack(() => void load());
  });

  async function updateIdentity(event: SubmitEvent) {
    event.preventDefault();
    if (draft.writing || isDm || !identity || !dirty || invalidAlias) return;
    draft.writing = true;
    problem = '';
    result = '';
    try {
      const saved = await api<Identity>(`${path}/identity`, {method: 'PUT', body: {mode: draft.mode, alias: aliasInput.error ? identity.alias : aliasInput.value || null}});
      draft.mode = saved.mode;
      draft.alias = saved.alias;
      draft.dirty = false;
      if (disposed) return;
      identity = saved;
      result = 'Identità pubblica aggiornata.';
      onUpdate();
    } catch (error) {
      problem = campaignError(error, 'Impossibile salvare l’identità pubblica.');
    } finally {
      draft.writing = false;
    }
  }

  async function askRemoval(member: Member) {
    selected = member.accountId;
    await tick();
    confirmRemove?.focus();
  }

  async function cancelRemoval(accountId: string) {
    selected = null;
    await tick();
    document.getElementById(`campaign-remove-${accountId}`)?.focus();
  }

  async function revoke(member: Member) {
    if (draft.writing || !canRemove || member.isOwner || selected !== member.accountId) return;
    draft.writing = true;
    problem = '';
    result = '';
    try {
      await api(`${path}/members/${member.accountId}`, {method: 'DELETE', body: {}});
      if (disposed) return;
      selected = null;
      members = null;
      result = 'Accesso alla campagna revocato.';
      onUpdate();
    } catch (error) {
      problem = errorStatus(error) === 409
        ? 'L’accesso del proprietario della campagna non può essere revocato.'
        : campaignError(error, 'Impossibile rimuovere il partecipante.');
      if (!disposed) onUpdate();
    } finally {
      draft.writing = false;
    }
  }
</script>

<div class="campaign-stack" data-pwa-update-blocked={selected !== null ? '' : undefined}>
  {#if problem}<p class="campaign-problem" role="alert">{problem}</p>{/if}
  {#if result}<p class="campaign-feedback" role="status">{result}</p>{/if}

  <section class="campaign-panel" aria-labelledby="campaign-people-roster">
    <h3 id="campaign-people-roster">Al tavolo</h3>
    <ul class="campaign-records">
      {#each people.people as person (person.accountId)}
        <li class="campaign-record campaign-record-line">
          <div class="participant-identity">
            {#if person.characterIllustrationUrl}
              {#key person.characterIllustrationUrl}
                <img src={person.characterIllustrationUrl} alt="Illustrazione del personaggio" width="56" height="56" loading="lazy" decoding="async" />
              {/key}
            {/if}
            <div>
              <strong>{person.displayName}</strong>
              {#if person.characterName && person.characterName !== person.displayName}
                <p class="campaign-muted">Personaggio · {person.characterName}</p>
              {/if}
              {#if person.characterClasses?.length || person.characterLevel !== undefined}
                <p class="campaign-muted">
                  {[person.characterClasses?.join(' / '), person.characterLevel === undefined ? undefined : `Livello ${person.characterLevel}`].filter(Boolean).join(' · ')}
                </p>
              {/if}
            </div>
          </div>
          <span class="campaign-record-role campaign-muted">{roleLabel(person.role)}{person.accountId === people.viewerAccountId ? ' · Tu' : ''}</span>
        </li>
      {/each}
    </ul>
  </section>

  {#if loadError}
    <div>
      <p class="campaign-problem" role="alert">{loadError}</p>
      <button type="button" class="campaign-retry" onclick={load}>Riprova</button>
    </div>
  {:else if canRemove}
    <section class="campaign-panel" aria-labelledby="campaign-members-title">
      <h3 id="campaign-members-title">Accessi alla campagna</h3>
      {#if members === null}
        <p class="campaign-muted" role="status">Caricamento accessi…</p>
      {:else}
        <ul class="campaign-records">
          {#each members as member (member.accountId)}
            <li class="campaign-record">
              <div class="campaign-record-line campaign-action-line">
                <div>
                  <strong>{member.name}</strong>
                  <p class="campaign-muted">{roleLabel(member.role)}{member.isOwner ? ' · Proprietario' : ''}</p>
                </div>
                {#if !member.isOwner}
                  <button type="button" id={`campaign-remove-${member.accountId}`} aria-label={`Rimuovi ${member.name}`} aria-expanded={selected === member.accountId} disabled={draft.writing || selected === member.accountId} onclick={() => askRemoval(member)}>Rimuovi</button>
                {/if}
              </div>
              {#if selected === member.accountId}
                <div class="campaign-inline">
                  <p>Revocare l’accesso a {member.name}?</p>
                  <div class="campaign-actions">
                    <button class="campaign-danger" type="button" bind:this={confirmRemove} disabled={draft.writing} onclick={() => revoke(member)}>Conferma rimozione</button>
                    <button type="button" disabled={draft.writing} onclick={() => cancelRemoval(member.accountId)}>Annulla</button>
                  </div>
                </div>
              {/if}
            </li>
          {/each}
        </ul>
      {/if}
    </section>
  {:else if !isDm}
    <section class="campaign-panel campaign-form-panel" aria-labelledby="campaign-identity-title">
      <h3 id="campaign-identity-title">Identità pubblica</h3>
      {#if identity}
        <form class="campaign-form" onsubmit={updateIdentity}>
          <label for="campaign-identity-mode">Come vuoi apparire alla campagna?</label>
          <select id="campaign-identity-mode" value={draft.mode} onchange={(event) => {
            draft.mode = event.currentTarget.value as Identity['mode'];
            draft.dirty = dirty;
          }} disabled={draft.writing}>
            <option value="account">Nome dell’account</option>
            <option value="character">Nome del personaggio</option>
            <option value="alias">Alias narrativo</option>
          </select>
          {#if draft.mode === 'alias'}
            <label for="campaign-identity-alias">Alias narrativo</label>
            <input id="campaign-identity-alias" value={draft.alias ?? ''} oninput={(event) => {
              draft.alias = event.currentTarget.value || null;
              draft.dirty = dirty;
            }} required disabled={draft.writing} aria-invalid={Boolean(aliasInput.error)}
              aria-describedby={aliasInput.error ? 'campaign-identity-alias-error' : undefined} />
            {#if aliasInput.error}<p id="campaign-identity-alias-error" class="campaign-problem" role="alert">{aliasInput.error}</p>{/if}
          {:else if draft.mode === 'character'}
            <p class="campaign-muted">Chi conosce il nome del tuo personaggio lo vede nell’elenco. Puoi rivelarlo dalla scheda o dall’elenco dei personaggi.</p>
          {/if}
          <button type="submit" class="campaign-primary" disabled={draft.writing || !dirty || invalidAlias}>Salva identità</button>
        </form>
      {:else}
        <p class="campaign-muted" role="status">Caricamento identità…</p>
      {/if}
    </section>
  {/if}
</div>

<style>
  .participant-identity {
    display: flex;
    flex-wrap: wrap;
    gap: .65rem;
    align-items: center;
  }

  .participant-identity > div {
    flex: 1 1 8rem;
    min-inline-size: 0;
  }

  .participant-identity img {
    display: block;
    inline-size: 3.5rem;
    block-size: 3.5rem;
    object-fit: cover;
    border: 1px solid var(--border);
    border-radius: .35rem;
    background: var(--surface);
  }
</style>
