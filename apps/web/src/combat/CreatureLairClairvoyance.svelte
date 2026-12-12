<script lang="ts">
  import CompanionDialog from '../game/runtime/CompanionDialog.svelte';
  import CombatCommandStatus from './CombatCommandStatus.svelte';
  import type { CombatParticipant } from './model';
  import type { CombatSession } from './session.svelte';

  let { participantId, session }: { participantId: string; session: CombatSession } = $props();
  let open = $state(false);
  let revision = $state<number>();
  let previous = $state<CombatParticipant['concentration']>();
  let confirmReplacement = $state(false);
  let castingMinutes = $state<number>();
  let uninterrupted = $state(false);
  let location = $state('');
  let distanceFeet = $state<number>();
  let familiarity = $state<'familiar' | 'obvious' | ''>('');
  let sense = $state<'seeing' | 'hearing' | ''>('');
  const stale = $derived(revision !== session.view?.active?.revision);
  const busy = $derived(session.busy || session.uncertain);

  function begin() {
    revision = session.view?.active?.revision;
    previous = session.view?.active?.participants.find(row => row.id === participantId)?.concentration;
    confirmReplacement = false;
    castingMinutes = undefined;
    uninterrupted = false;
    location = '';
    distanceFeet = undefined;
    familiarity = '';
    sense = '';
    open = true;
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (stale || busy || !uninterrupted || !familiarity || !sense || (previous && !confirmReplacement)) return;
    if (await session.command('creatureAction', { participantId, operation: 'attestLairConcentration', attestation: {
      expectedConcentrationId:previous?.id ?? null, confirmReplacement, castingMinutes, uninterrupted,
      sensor:{ location:location.trim(), distanceFeet, familiarity, sense },
    }}, revision)) open = false;
  }
</script>

<button class="shell-button" type="button" disabled={busy} onclick={begin}>Registra Chiaroveggenza in tana</button>

{#if open}
  <CompanionDialog title="Chiaroveggenza in tana" busy={session.busy} onclose={() => open = false}>
    <CombatCommandStatus {session} onresolved={() => open = false} />
    {#if stale && !busy}<p class="shell-hint">L’incontro è cambiato. Riapri il comando dallo stato aggiornato.</p>{/if}
    <form class="cb-form" onsubmit={submit}>
      <p>Intelligenza · Nessun componente</p>
      <label class="shell-field">Minuti di lancio trascorsi in tana
        <input type="number" min="10" step="1" bind:value={castingMinutes} required />
      </label>
      <label><input type="checkbox" bind:checked={uninterrupted} required /> Lancio completato senza interruzioni</label>
      <label class="shell-field">Posizione del sensore<input bind:value={location} maxlength="240" required /></label>
      <label class="shell-field">Distanza in piedi<input type="number" min="0" max="5280" step="1" bind:value={distanceFeet} required /></label>
      <label class="shell-field">Tipo di luogo
        <select bind:value={familiarity} required>
          <option value="">Seleziona il tipo di luogo</option><option value="familiar">Familiare</option><option value="obvious">Sconosciuto ma evidente</option>
        </select>
      </label>
      <label class="shell-field">Senso iniziale
        <select bind:value={sense} required>
          <option value="">Seleziona il senso</option><option value="seeing">Vista</option><option value="hearing">Udito</option>
        </select>
      </label>
      {#if previous}<label><input type="checkbox" bind:checked={confirmReplacement} required /> Sostituisci {previous.name}</label>{/if}
      <button class="shell-button shell-primary" disabled={stale || busy}>Registra lancio</button>
    </form>
  </CompanionDialog>
{/if}
