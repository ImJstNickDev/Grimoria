<script lang="ts">
  import { onDestroy, untrack } from 'svelte';
  import { validateTextInput } from '../ui/text-input';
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
  const messageInput = $derived(validateTextInput(message, 2000));
  const pendingWork = $derived(Boolean(messageInput.value) || submitting || uncertain !== undefined);
  const canSend = $derived(ready && !submitting && Boolean(recipient)
    && (uncertain !== undefined || (Boolean(messageInput.value) && !messageInput.error && prepared?.recipientId === recipientId)));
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
      payload: { recipientId: recipient.id, message: messageInput.value },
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

<section class="composer" hidden={!visible} aria-label="Invia una notifica"
  data-pwa-update-blocked={pendingWork ? '' : undefined}>
  <h3>Invia una notifica</h3>
  {#if players.length === 0 && ready}
    <p>Nessun giocatore disponibile come destinatario.</p>
  {:else}
    <form onsubmit={send} aria-busy={submitting}>
      <label class="shell-field">
        Destinatario
        <select value={recipientId} onchange={changeRecipient} disabled={!ready || submitting || Boolean(uncertain)} required>
          <option value="">Scegli un giocatore</option>
          {#each players as player (player.id)}
            <option value={player.id}>{player.name}</option>
          {/each}
        </select>
      </label>
      <label class="shell-field">
        Messaggio
        <textarea bind:value={message} rows="3" required aria-invalid={Boolean(messageInput.error)}
          aria-describedby={messageInput.error ? 'notification-message-error' : undefined}
          disabled={!ready || submitting || Boolean(uncertain)}></textarea>
      </label>
      {#if messageInput.error}<p id="notification-message-error" class="validation-error" role="alert">{messageInput.error}</p>{/if}
      <div class="composer-actions">
        <button type="submit" class="shell-button shell-primary" disabled={!canSend}>
          {submitting ? 'Invio in corso…' : uncertain ? 'Riprova l’invio' : 'Invia notifica'}
        </button>
        {#if pendingWork && !submitting}
          <button class="shell-button" type="button" onclick={clearDraft}>{uncertain ? 'Abbandona tentativo' : 'Cancella bozza'}</button>
        {/if}
      </div>
      {#if revisionError}
        <div class="revision-feedback">
          <p role="alert">{revisionError}</p>
          <button class="shell-button" type="button" onclick={() => revisionRetry += 1} disabled={!ready}>Riprova a verificare</button>
        </div>
      {/if}
    </form>
  {/if}
  {#if outcome}<p class="feedback" role="status">{outcome}</p>{/if}
</section>

<style>
  .composer, form {
    display: grid;
    gap: .75rem;
    min-width: 0;
  }

  .composer {
    padding-block-start: var(--campaign-row-space, .85rem);
    border-block-start: 1px solid var(--border);
  }

  .composer[hidden] {
    display: none;
  }

  h3 {
    margin: 0;
    color: var(--ink);
    font: var(--section-size)/var(--section-line-height) var(--heading);
  }

  p {
    margin: 0;
    color: var(--muted);
    font-size: .88rem;
    overflow-wrap: anywhere;
  }

  .composer-actions, .revision-feedback {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: .35rem .65rem;
  }

  .feedback, .revision-feedback {
    border-top: 1px solid var(--border);
    padding-top: .6rem;
  }

  .validation-error, .revision-feedback p {
    color: var(--error);
  }
</style>
