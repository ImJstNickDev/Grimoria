<script lang="ts">
  import { onDestroy, untrack } from 'svelte';
  import { api, errorMessage } from '../ui/api';
  import { LiveCommandError, type LiveClient, type NotificationCommand } from './client';

  interface Props {
    campaignId: string;
    sessionId: string;
    players: { id: string; name: string }[];
    ready: boolean;
    visible: boolean;
    live: LiveClient;
  }

  let { campaignId, sessionId, players, ready, visible, live }: Props = $props();
  let recipientId = $state('');
  let message = $state('');
  let prepared = $state<{ recipientId: string; revision: string | null }>();
  let submitting = $state(false);
  let uncertain = $state<NotificationCommand>();
  let outcome = $state('');
  let revisionError = $state('');
  let revisionRetry = $state(0);
  let destroyed = false;
  const recipient = $derived(players.find(player => player.id === recipientId));
  const pendingWork = $derived(Boolean(message.trim()) || submitting || uncertain !== undefined);
  const canSend = $derived(ready && !submitting && Boolean(recipient)
    && (uncertain !== undefined || (Boolean(message.trim()) && prepared?.recipientId === recipientId)));
  const base = $derived(`/campaigns/${campaignId}/sessions/${sessionId}`);

  $effect(() => {
    const path = base;
    const id = recipient?.id;
    void revisionRetry;
    if (!ready || !id || untrack(() => prepared?.recipientId === id || uncertain !== undefined)) return;
    revisionError = '';
    const request = new AbortController();
    void api<{ revision: string | null }>(`${path}/notifications/revision?recipientId=${encodeURIComponent(id)}`, {
      signal: request.signal,
    }).then(({ revision }) => {
      if (!request.signal.aborted) prepared = { recipientId: id, revision };
    }).catch((error: unknown) => {
      if (!request.signal.aborted) revisionError = errorMessage(error, 'Impossibile verificare il destinatario.');
    });
    return () => request.abort();
  });

  $effect(() => {
    if (ready && recipientId && !recipient) {
      untrack(() => {
        clearDraft();
        outcome = 'Il destinatario non è più disponibile.';
      });
    }
  });

  function clearDraft() {
    recipientId = '';
    message = '';
    prepared = undefined;
    uncertain = undefined;
    revisionError = '';
    outcome = '';
  }

  function changeRecipient(event: Event) {
    recipientId = (event.currentTarget as HTMLSelectElement).value;
    prepared = undefined;
    revisionError = '';
    outcome = '';
  }

  async function send(event: SubmitEvent) {
    event.preventDefault();
    if (!canSend || !recipient) return;

    const command: NotificationCommand = uncertain ?? {
      protocolVersion: 1,
      commandId: crypto.randomUUID(),
      type: 'notification.send',
      expectedRevision: prepared?.revision ?? null,
      payload: { recipientId: recipient.id, message: message.trim() },
    };
    submitting = true;
    outcome = '';
    try {
      const result = await live.send(campaignId, sessionId, command);
      if (destroyed) return;
      uncertain = undefined;
      prepared = { recipientId: recipient.id, revision: result.revision };
      if (result.status === 'conflict') {
        outcome = 'La revisione è cambiata. Verifica il messaggio, poi invialo di nuovo.';
      } else {
        message = '';
        outcome = 'Notifica inviata.';
      }
    } catch (error) {
      if (destroyed) return;
      if (error instanceof LiveCommandError && error.code === 'uncertain') {
        uncertain = command;
        outcome = 'Conferma non ricevuta. Riprova lo stesso invio quando la diretta è di nuovo disponibile.';
      } else if (error instanceof LiveCommandError && error.code === 'not_ready') {
        outcome = 'Attendi che la diretta sia sincronizzata.';
      } else {
        uncertain = undefined;
        outcome = 'Invio non riuscito. Verifica che il destinatario sia ancora disponibile.';
      }
    } finally {
      if (!destroyed) submitting = false;
    }
  }

  onDestroy(() => { destroyed = true; });
</script>

<section class="campaign-panel composer" hidden={!visible} aria-label="Invia una notifica"
  data-pwa-update-blocked={pendingWork ? '' : undefined}>
  <h3>Invia una notifica</h3>
  {#if players.length === 0 && ready}
    <p>Nessun giocatore disponibile come destinatario.</p>
  {:else}
    <form onsubmit={send}>
      <label>
        Destinatario
        <select value={recipientId} onchange={changeRecipient} disabled={!ready || submitting || Boolean(uncertain)} required>
          <option value="">Scegli un giocatore</option>
          {#each players as player (player.id)}
            <option value={player.id}>{player.name}</option>
          {/each}
        </select>
      </label>
      <label>
        Messaggio
        <textarea bind:value={message} maxlength="2000" rows="3" required
          disabled={!ready || submitting || Boolean(uncertain)}></textarea>
      </label>
      <div class="composer-actions">
        <button type="submit" class="campaign-primary" disabled={!canSend}>
          {submitting ? 'Invio in corso…' : uncertain ? 'Riprova l’invio' : 'Invia notifica'}
        </button>
        {#if pendingWork && !submitting}
          <button type="button" onclick={clearDraft}>{uncertain ? 'Abbandona tentativo' : 'Cancella bozza'}</button>
        {/if}
      </div>
      {#if revisionError}
        <p role="alert">{revisionError}</p>
        <button type="button" onclick={() => revisionRetry += 1}>Riprova a verificare</button>
      {/if}
    </form>
  {/if}
  {#if outcome}<p role="status">{outcome}</p>{/if}
</section>

<style>
  .composer, form, label {
    display: grid;
    gap: .8rem;
  }

  .composer[hidden] {
    display: none;
  }

  h3, p {
    margin: 0;
  }

  label {
    min-width: 0;
    gap: .35rem;
  }

  select, textarea {
    min-height: 2.75rem;
    min-width: 0;
    width: 100%;
    padding: .5rem .65rem;
    border: 1px solid var(--border);
    border-radius: .45rem;
    color: inherit;
    background: #17141e;
    font: inherit;
  }

  select:focus-visible, textarea:focus-visible {
    outline: 2px solid #ffe4b9;
    outline-offset: 3px;
  }

  textarea {
    resize: vertical;
  }

  .composer-actions {
    display: flex;
    flex-wrap: wrap;
    gap: .6rem;
  }

  button {
    min-height: 2.75rem;
  }
</style>
