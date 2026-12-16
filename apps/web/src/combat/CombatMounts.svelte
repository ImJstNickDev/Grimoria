<script lang="ts">
  import { onMount } from 'svelte';
  import CompanionDialog from '../game/runtime/CompanionDialog.svelte';
  import { campaignOverlays } from '../ui/overlay-session';
  import CombatCommandStatus from './CombatCommandStatus.svelte';
  import type { Encounter } from './model';
  import type { CombatSession } from './session.svelte';

  let { encounter, session }: { encounter: Encounter; session: CombatSession } = $props();
  const formId = $props.id();
  let open = $state(false);
  let riderId = $state('');
  let position = $state('');
  let openedRevision = $state<number>();
  const participants = $derived(encounter.participants.filter(row => !row.dead && !row.transformedObject));
  const busy = $derived(session.busy || session.uncertain);
  const stale = $derived(encounter.revision !== openedRevision);

  function close() { open = false; }
  onMount(() => campaignOverlays.register(close));

  function show() {
    openedRevision = encounter.revision;
    riderId = '';
    position = '';
    open = true;
  }
  function selectRider(id: string) {
    riderId = id;
    position = encounter.mounted?.find(pair => pair.riderId === id)?.mountId ?? '';
  }
  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (busy || stale || !riderId || !position) return;
    if (await session.command('attestMountedPosition', {riderId, mountId: position === 'dismounted' ? null : position},
      openedRevision, encounter.id)) close();
  }
</script>

{#if participants.length > 1}
  <button type="button" class="shell-button" disabled={busy} onclick={show}>Posizione in sella</button>
{/if}

{#if open}
  <CompanionDialog title="Posizione in sella" busy={session.busy} onclose={close}>
    <CombatCommandStatus {session} onresolved={close} />
    <form class="cb-form" onsubmit={submit}>
      <p class="shell-hint">Registra la posizione già risolta al tavolo.</p>
      <div class="shell-field">
        <label for={formId + '-rider'}>Partecipante in sella</label>
        <select id={formId + '-rider'} value={riderId} oninput={event => selectRider(event.currentTarget.value)} disabled={busy} required>
          <option value="">Scegli un partecipante</option>
          {#each participants as row (row.id)}<option value={row.id}>{row.name}</option>{/each}
        </select>
      </div>
      <div class="shell-field">
        <label for={formId + '-mount'}>Posizione del partecipante</label>
        <select id={formId + '-mount'} bind:value={position} disabled={busy || !riderId} required>
          <option value="">Indica la posizione</option>
          <option value="dismounted">Fuori sella</option>
          {#each participants.filter(row => row.id !== riderId) as row (row.id)}<option value={row.id}>In sella a {row.name}</option>{/each}
        </select>
      </div>
      {#if stale && !busy}<p class="shell-hint" role="status">L’incontro è cambiato. Riapri la posizione per aggiornare i dati.</p>{/if}
      <button type="submit" class="shell-button shell-primary" disabled={busy || stale || !riderId || !position}>Conferma la posizione</button>
    </form>
  </CompanionDialog>
{/if}
