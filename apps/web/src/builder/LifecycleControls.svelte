<script lang="ts">
  import { tick } from 'svelte';
  import { campaignPath, errorStatus } from '../campaigns/api';
  import { api } from '../ui/api';
  import { changeDeath, dmError, unlockLevel } from './dm-api';
  import ResurrectionForm from './ResurrectionForm.svelte';
  import type { AdvancementWindow, DeathAction, DeathState } from './dm-api';
  import './dm-controls.css';

  let {campaignId, characterId, revision, deathState, advancement, status, isDm, isOwner, canAdvance,
    mechanicsSuspended = false, canArchiveForCatalogReview = false, onUpdate}: {
    campaignId: string;
    characterId: string;
    revision: number;
    deathState: DeathState;
    advancement: AdvancementWindow | null;
    status: 'inactive' | 'active' | 'archived';
    isDm: boolean;
    isOwner: boolean;
    canAdvance: boolean;
    mechanicsSuspended?: boolean;
    canArchiveForCatalogReview?: boolean;
    onUpdate: () => void;
  } = $props();

  let writing = $state(false);
  let confirmArchive = $state(false);
  let archiveButton = $state<HTMLButtonElement>();
  let cancelButton = $state<HTMLButtonElement>();
  let actionRevision = $state<number | null>(null);
  let problem = $state('');
  let notice = $state('');
  const confirming = $derived(confirmArchive && (deathState === 'pending' || canArchiveForCatalogReview) && actionRevision === revision);

  async function setConfirmation(next: boolean) {
    confirmArchive = next;
    actionRevision = next ? revision : null;
    await tick();
    (next ? cancelButton : archiveButton)?.focus();
  }

  async function perform(action: DeathAction | 'unlock' | 'archiveForReview') {
    if (writing || !isDm || status !== 'active'
      || ((action === 'finalize' || action === 'archiveForReview') && !confirming)) return;
    writing = true;
    problem = '';
    notice = '';
    try {
      if (action === 'archiveForReview') {
        await api(`${campaignPath(campaignId)}/characters/${encodeURIComponent(characterId)}/archive`,
          {method: 'POST', body: {}});
        notice = 'Scheda archiviata e consultabile nello storico.';
      } else if (action === 'unlock') {
        await unlockLevel(campaignId, characterId, revision);
        notice = 'Il prossimo livello è disponibile per il giocatore.';
      } else {
        await changeDeath(campaignId, characterId, action, revision);
        notice = {
          declare: 'Esito di morte registrato. La scheda è ancora attiva.',
          reverse: 'Esito di morte revocato.',
          finalize: 'Scheda archiviata. Il giocatore può attivare un altro personaggio.',
        }[action];
      }
      confirmArchive = false;
      actionRevision = null;
      onUpdate();
    } catch (error) {
      if (errorStatus(error) === 409) {
        confirmArchive = false;
        actionRevision = null;
        onUpdate();
      }
      problem = dmError(error, 'Impossibile aggiornare la scheda.');
    } finally {
      writing = false;
    }
  }
</script>

{#if (isDm || isOwner) && (status === 'active' || deathState === 'finalized')}
  <section class="campaign-panel dm-controls" aria-labelledby="character-lifecycle-heading"
    data-pwa-update-blocked={writing || confirming ? '' : undefined}>
    <h3 id="character-lifecycle-heading">Stato e avanzamento</h3>

    {#if canArchiveForCatalogReview}
      <p class="campaign-muted">Questa scheda conserva un’origine Homebrew da riconciliare.</p>
      <div class="campaign-actions">
        <button type="button" class="campaign-danger" disabled={writing || confirming} aria-expanded={confirming}
          bind:this={archiveButton} onclick={() => setConfirmation(true)}>Archivia la scheda</button>
      </div>
    {:else if mechanicsSuspended}
      <p class="campaign-muted">Il Dungeon Master può verificare le origini nel Compendium.</p>
    {:else if deathState === 'finalized'}
      <p class="campaign-muted">Scheda archiviata dopo la conferma della morte.</p>
      {#if isDm}<ResurrectionForm {campaignId} {characterId} onUpdate={() => {
        problem = '';
        notice = 'Resurrezione registrata. La scheda è attiva.';
        onUpdate();
      }} />{/if}
    {:else if deathState === 'pending'}
      <p class="campaign-muted">Esito di morte in attesa di conferma. La scheda è ancora attiva.</p>
      {#if isDm}
        <div class="campaign-actions">
          <button type="button" disabled={writing || confirming} onclick={() => perform('reverse')}>Revoca l’esito di morte</button>
          <button type="button" class="campaign-danger" disabled={writing || confirming} aria-expanded={confirming}
            bind:this={archiveButton} onclick={() => setConfirmation(true)}>Archivia la scheda</button>
        </div>
      {/if}
    {:else if isDm}
      <div class="campaign-actions">
        <button type="button" disabled={writing} onclick={() => perform('declare')}>Registra esito di morte</button>
      </div>
    {/if}

    {#if confirming && isDm}
      <div class="campaign-inline">
        <p>{canArchiveForCatalogReview
          ? 'La scheda resterà consultabile con i dati acquisiti. Confermi l’archiviazione?'
          : 'Confermi la morte? La scheda resterà consultabile e il giocatore potrà attivarne un’altra.'}</p>
        <div class="campaign-actions">
          <button type="button" disabled={writing} onclick={() => setConfirmation(false)} bind:this={cancelButton}>Annulla</button>
          <button type="button" class="campaign-danger" disabled={writing}
            onclick={() => perform(canArchiveForCatalogReview ? 'archiveForReview' : 'finalize')}>Conferma archiviazione</button>
        </div>
      </div>
    {/if}

    {#if status === 'active' && deathState === 'alive' && !mechanicsSuspended}
      {#if advancement}
        <p class="campaign-muted">Livello {advancement.toLevel} sbloccato.</p>
      {:else if isDm && canAdvance}
        <div class="campaign-actions">
          <button type="button" class="campaign-primary" disabled={writing} onclick={() => perform('unlock')}>Sblocca il prossimo livello</button>
        </div>
      {:else if isOwner && canAdvance}
        <p class="campaign-muted">Il prossimo livello sarà disponibile quando Il Dungeon Master lo sbloccherà.</p>
      {/if}
    {/if}
    {#if problem}<p class="campaign-problem" role="alert">{problem}</p>{/if}
    {#if notice}<p class="campaign-feedback" role="status">{notice}</p>{/if}
  </section>
{/if}
