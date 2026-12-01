<script lang="ts">
  import { onDestroy, tick, untrack } from 'svelte';
  import { api } from '../ui/api';
  import { campaignDate, campaignError, campaignPath, roleLabel } from './api';
  import type { Campaign, CampaignRole, Invite } from './api';
  import type { InviteDraft } from './drafts';
  import { latestRequest } from './view';

  let { draft = $bindable(), campaign, revision, onUpdate }: {draft: InviteDraft; campaign: Campaign; revision: number; onUpdate: () => void} = $props();
  let invites = $state<Invite[] | null>(null);
  let link = $state<{id: string; url: string} | null>(null);
  let selected = $state<string | null>(null);
  let linkField = $state<HTMLInputElement>();
  let confirmRevoke = $state<HTMLButtonElement>();
  let newInviteButton = $state<HTMLButtonElement>();
  let loadingError = $state('');
  let problem = $state('');
  let notice = $state('');
  let disposed = false;
  const requests = latestRequest();
  const path = $derived(`${campaignPath(campaign.id)}/invites`);
  const effectiveRole = $derived(draft.role || (campaign.capabilities.invitePlayers ? 'player' : 'dm'));

  onDestroy(() => {
    disposed = true;
    requests.cancel();
  });

  async function load() {
    const request = requests.begin();
    invites = null;
    loadingError = '';
    try {
      const available = await api<{invites: Invite[]}>(path, {signal: request.signal});
      if (request.current()) {
        invites = available.invites;
        if (!invites.some(invite => invite.id === selected && inviteStatus(invite) === 'Valido')) selected = null;
      }
    } catch (error) {
      if (request.current()) loadingError = campaignError(error, 'Impossibile caricare gli inviti.');
    }
  }

  $effect(() => {
    void revision;
    untrack(() => void load());
  });

  function inviteStatus(invite: Invite) {
    if (invite.revoked) return 'Revocato';
    if (invite.uses >= invite.maxUses) return 'Esaurito';
    if (Date.parse(invite.expiresAt) <= Date.now()) return 'Scaduto';
    return 'Valido';
  }

  async function create(event: SubmitEvent) {
    event.preventDefault();
    if (draft.writing || (effectiveRole === 'dm' ? !campaign.capabilities.inviteDungeonMasters : !campaign.capabilities.invitePlayers)) return;
    draft.writing = true;
    problem = '';
    notice = '';
    try {
      const {invite, token} = await api<{invite: Invite; token: string}>(path, {
        method: 'POST', body: {role: effectiveRole, maxUses: draft.maxUses, expiresInHours: draft.expiresInHours},
      });
      draft.role = '';
      draft.maxUses = 1;
      draft.expiresInHours = 168;
      if (disposed) return;
      const url = new URL('/', window.location.origin);
      url.hash = `campaign=${encodeURIComponent(token)}`;
      link = {id: invite.id, url: url.href};
      onUpdate();
      await tick();
      linkField?.focus();
      linkField?.select();
    } catch (error) {
      problem = campaignError(error, 'Impossibile creare l’invito.');
    } finally {
      draft.writing = false;
    }
  }

  async function copy() {
    if (!link) return;
    try {
      await navigator.clipboard.writeText(link.url);
      notice = 'Link copiato.';
    } catch {
      linkField?.focus();
      linkField?.select();
      notice = 'Link selezionato. Copialo con la tastiera o il menu del dispositivo.';
    }
  }

  async function askRevocation(invite: Invite) {
    selected = invite.id;
    await tick();
    confirmRevoke?.focus();
  }

  async function endRevocation(inviteId: string) {
    selected = null;
    await tick();
    document.getElementById(`campaign-revoke-invite-${inviteId}`)?.focus();
  }

  async function closeLink() {
    link = null;
    notice = '';
    await tick();
    newInviteButton?.focus();
  }

  async function revoke(invite: Invite) {
    if (draft.writing || selected !== invite.id || invite.revoked) return;
    draft.writing = true;
    problem = '';
    notice = '';
    try {
      await api(`${path}/${invite.id}`, {method: 'DELETE', body: {}});
      if (disposed) return;
      if (link?.id === invite.id) link = null;
      selected = null;
      notice = 'Invito revocato.';
      onUpdate();
    } catch (error) {
      problem = campaignError(error, 'Impossibile revocare l’invito.');
      if (!disposed) onUpdate();
    } finally {
      draft.writing = false;
    }
  }
</script>

<div class="campaign-stack" data-pwa-update-blocked={link !== null || selected !== null ? '' : undefined}>
  {#if problem}<p class="campaign-problem" role="alert">{problem}</p>{/if}
  {#if notice}<p class="campaign-feedback" role="status">{notice}</p>{/if}
  <section class="campaign-panel campaign-form-panel" aria-labelledby="campaign-new-invite">
    <h3 id="campaign-new-invite">Nuovo invito</h3>
    <form class="campaign-form" onsubmit={create}>
      <label for="campaign-invite-role">Ruolo nella campagna</label>
      <select id="campaign-invite-role" value={effectiveRole} onchange={(event) => draft.role = event.currentTarget.value === (campaign.capabilities.invitePlayers ? 'player' : 'dm') ? '' : event.currentTarget.value as CampaignRole} disabled={draft.writing}>
        {#if campaign.capabilities.invitePlayers}<option value="player">{roleLabel('player')}</option>{/if}
        {#if campaign.capabilities.inviteDungeonMasters}<option value="dm">{roleLabel('dm')}</option>{/if}
      </select>
      <div class="campaign-form-columns">
        <div>
          <label for="campaign-invite-uses">Numero di utilizzi</label>
          <input id="campaign-invite-uses" type="number" min="1" max="100" step="1" required bind:value={draft.maxUses} disabled={draft.writing} />
        </div>
        <div>
          <label for="campaign-invite-expiry">Validità in ore</label>
          <input id="campaign-invite-expiry" type="number" min="1" max="720" step="1" required bind:value={draft.expiresInHours} disabled={draft.writing} />
        </div>
      </div>
      <button type="submit" class="campaign-primary" disabled={draft.writing || link !== null} bind:this={newInviteButton}>Genera invito</button>
    </form>
    {#if link}
      <div class="campaign-form campaign-inline">
        <p>Condividi questo link con chi vuoi invitare. Il link è disponibile qui fino alla chiusura del pannello.</p>
        <label for="campaign-invite-link">Link d’invito</label>
        <input id="campaign-invite-link" type="url" autocomplete="off" data-op-ignore readonly value={link.url} bind:this={linkField} />
        <div class="campaign-actions">
          <button type="button" class="campaign-primary" onclick={copy}>Copia link</button>
          <button type="button" onclick={closeLink}>Chiudi link</button>
        </div>
      </div>
    {/if}
  </section>

  <section class="campaign-panel" aria-labelledby="campaign-invite-history">
    <h3 id="campaign-invite-history">Inviti della campagna</h3>
    {#if loadingError}
      <p class="campaign-problem" role="alert">{loadingError}</p>
      <button type="button" onclick={load}>Riprova</button>
    {:else if invites === null}
      <p class="campaign-muted" role="status">Caricamento inviti…</p>
    {:else if invites.length === 0}
      <p class="campaign-muted">Non hai ancora creato inviti.</p>
    {:else}
      <ul class="campaign-records">
        {#each invites as invite (invite.id)}
          {@const expiration = new Date(invite.expiresAt)}
          {@const status = inviteStatus(invite)}
          <li class="campaign-record">
            <div class="campaign-record-line campaign-action-line">
              <div>
                <strong>{roleLabel(invite.role)}</strong>
                <p class="campaign-muted"><span class:campaign-feedback={status === 'Valido'}>{status}</span> · {invite.uses}/{invite.maxUses} utilizzi</p>
                <p class="campaign-muted">Scadenza <time datetime={invite.expiresAt}>{campaignDate.format(expiration)}</time></p>
              </div>
              {#if status === 'Valido'}
                <button type="button" id={`campaign-revoke-invite-${invite.id}`} aria-label={`Revoca invito per ${roleLabel(invite.role)}, scadenza ${campaignDate.format(expiration)}`} aria-expanded={selected === invite.id} disabled={draft.writing || selected === invite.id} onclick={() => askRevocation(invite)}>Revoca invito</button>
              {/if}
            </div>
            {#if selected === invite.id && status === 'Valido'}
              <div class="campaign-inline">
                <p>Revocare questo invito alla campagna?</p>
                <div class="campaign-actions">
                  <button type="button" class="campaign-danger" disabled={draft.writing} bind:this={confirmRevoke} onclick={() => revoke(invite)}>Conferma revoca</button>
                  <button type="button" disabled={draft.writing} onclick={() => endRevocation(invite.id)}>Annulla</button>
                </div>
              </div>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
  </section>
</div>
