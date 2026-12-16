<script lang="ts">
  import { onMount } from 'svelte';
  import { campaignOverlays } from '../ui/overlay-session';
  import CompanionDialog from '../game/runtime/CompanionDialog.svelte';
  import CombatCommandStatus from './CombatCommandStatus.svelte';
  import type { CombatParticipant } from './model';
  import type { CombatSession } from './session.svelte';

  let { participant, participants, session, isDm }: {
    participant: CombatParticipant; participants: CombatParticipant[]; session: CombatSession; isDm: boolean;
  } = $props();
  let operation = $state<'dismissSummon' | 'expireSummon' | 'dispelObjectForm'>();
  const controller = $derived(participants.find(p => p.characterId && p.characterId === participant.controller));
  const busy = $derived(session.busy || session.uncertain);

  onMount(() => campaignOverlays.register(() => { operation = undefined; }));

  async function confirm() {
    if (!operation) return;
    if (await session.command(operation, {
      participantId: operation === 'dispelObjectForm' ? participant.id : controller?.id ?? participant.id, summonId: participant.id,
      elapsedMinutes: operation === 'expireSummon' ? participant.summonDurationMinutes : undefined,
    }, isDm ? undefined : controller?.actionRevision)) operation = undefined;
  }
</script>

<div class="cb-actions">
  {#if participant.summonCanDismiss && controller}
    <button class="shell-button" type="button" disabled={busy} onclick={() => operation = 'dismissSummon'}>Congeda</button>
  {/if}
  {#if isDm && participant.summonDurationMinutes}
    <button class="shell-button" type="button" disabled={busy} onclick={() => operation = 'expireSummon'}>Registra scadenza</button>
  {/if}
  {#if isDm && participant.transformedObject}
    <button class="shell-button" type="button" disabled={busy} onclick={() => operation = 'dispelObjectForm'}>Attesta dissoluzione</button>
  {/if}
</div>
{#if operation}
  <CompanionDialog title={operation === 'dismissSummon' ? 'Congeda evocazione' : operation === 'dispelObjectForm' ? 'Attesta dissoluzione' : 'Attesta scadenza'} busy={session.busy} onclose={() => operation = undefined}>
    <div class="cb-form">
      {#if operation === 'dismissSummon'}<p>Congedare {participant.name}?</p>
      {:else if operation === 'dispelObjectForm'}<p>Confermi la dissoluzione risolta al tavolo? L’oggetto torna disponibile nel suo deposito.</p>
      {:else}<p>Confermi che dall’evocazione di {participant.name} sono trascorsi almeno {participant.summonDurationMinutes} minuti nel mondo di gioco?</p>{/if}
      <button class="shell-button shell-primary" type="button" disabled={busy} onclick={confirm}>Conferma</button>
      <CombatCommandStatus {session} />
    </div>
  </CompanionDialog>
{/if}
