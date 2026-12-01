<script lang="ts">
  import { tick } from 'svelte';
  import { errorStatus } from '../campaigns/api';
  import { changeDeath, dmError, unlockLevel } from './dm-api';
  import type { AdvancementWindow, DeathAction, DeathState } from './dm-api';
  import './dm-controls.css';

  let {campaignId, characterId, revision, deathState, advancement, status, isDm, isOwner, canAdvance, onUpdate}: {
    campaignId: string;
    characterId: string;
    revision: number;
    deathState: DeathState;
    advancement: AdvancementWindow | null;
    status: 'inactive' | 'active' | 'archived';
    isDm: boolean;
    isOwner: boolean;
    canAdvance: boolean;
    onUpdate: () => void;
  } = $props();

  let writing = $state(false);
  let confirmArchive = $state(false);
  let archiveButton = $state<HTMLButtonElement>();
  let cancelButton = $state<HTMLButtonElement>();
  let actionRevision = $state<number | null>(null);
  let problem = $state('');
  let notice = $state('');
  const confirming = $derived(confirmArchive && deathState === 'pending' && actionRevision === revision);

  async function setConfirmation(next: boolean) {
    confirmArchive = next;
    actionRevision = next ? revision : null;
    await tick();
    (next ? cancelButton : archiveButton)?.focus();
  }

  async function perform(action: DeathAction | 'unlock') {
    if (writing || !isDm || status !== 'active' || (action === 'finalize' && !confirming)) return;
    writing = true;
    problem = '';
    notice = '';
    try {
      if (action === 'unlock') {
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

    {#if deathState === 'finalized'}
      <p class="campaign-muted">Scheda archiviata dopo la conferma della morte.</p>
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
        <p>Confermi la morte? La scheda resterà consultabile e il giocatore potrà attivarne un’altra.</p>
        <div class="campaign-actions">
          <button type="button" disabled={writing} onclick={() => setConfirmation(false)} bind:this={cancelButton}>Annulla</button>
          <button type="button" class="campaign-danger" disabled={writing} onclick={() => perform('finalize')}>Conferma archiviazione</button>
        </div>
      </div>
    {/if}

    {#if status === 'active' && deathState === 'alive'}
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
