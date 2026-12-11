<script lang="ts">
  import CompanionDialog from '../game/runtime/CompanionDialog.svelte';
  import type { CombatParticipant } from './model';
  import type { CombatSession } from './session.svelte';

  let {participant, session, isDm = false}: {
    participant: CombatParticipant; session: CombatSession; isDm?: boolean;
  } = $props();

  let pending = $state<{effectId: string; revision: number}>();
  const revision = $derived(isDm ? session.view?.active?.revision : participant.actionRevision);
  const stale = $derived(pending?.revision !== revision || pending?.effectId !== participant.formExit?.effectId);
  const busy = $derived(session.busy || session.uncertain);

  function open() {
    if (participant.formExit?.available && revision !== undefined) {
      pending = {effectId: participant.formExit.effectId, revision};
    }
  }

  async function end() {
    if (!pending || stale) return;
    if (await session.command('endCreatureForm', {
      participantId: participant.id,
      effectId: pending.effectId,
    }, pending.revision)) pending = undefined;
  }
</script>

{#if participant.formExit}
  <button type="button" class="shell-button" disabled={busy || !participant.formExit.available} onclick={open}>Termina forma · Azione bonus</button>
{/if}
{#if pending}
  <CompanionDialog title="Terminare la forma?" busy={session.busy} onclose={() => pending = undefined}>
    <p>{participant.name} spende la propria azione bonus per tornare alla forma originale.</p>
    <div class="cb-actions">
      <button type="button" class="shell-button shell-primary" disabled={busy || stale} onclick={end}>Conferma azione bonus</button>
      <button type="button" class="shell-button" disabled={session.busy} onclick={() => pending = undefined}>Annulla</button>
    </div>
  </CompanionDialog>
{/if}
