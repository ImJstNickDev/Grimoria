<script lang="ts">
  import CompanionDialog from '../game/runtime/CompanionDialog.svelte';
  import CombatCommandStatus from './CombatCommandStatus.svelte';
  import type { BoundCallCandidate, BoundCallState, BoundCreatureCall, CombatParticipant, Encounter } from './model';
  import type { CombatSession } from './session.svelte';

  let { encounter, session, participant }: {
    encounter: Encounter; session: CombatSession; participant?: CombatParticipant;
  } = $props();

  const labels: Record<BoundCallState, string> = {
    bound: 'Creatura presente', absent: 'Disponibile al richiamo', ready: 'Disponibile al richiamo',
    scheduled: 'Richiamo in attesa del prossimo turno',
    awaitingPlacement: 'Collocazione da confermare', arrived: 'Richiamo risolto',
    unavailable: 'Richiamo indisponibile', detached: 'Associazione terminata',
  };
  const calls = $derived(encounter.boundCreatureCalls?.calls.filter(call =>
    !participant || participant.id === call.participantId) ?? []);
  const candidates = $derived(participant ? [] : encounter.boundCreatureCalls?.candidates ?? []);
  const busy = $derived(session.busy || session.uncertain);

  let form = $state<{ mode: 'bind' | 'reattest'; source: BoundCallCandidate }
    | { mode: 'schedule' | 'place' | 'detach'; source: BoundCreatureCall }>();
  let revision = $state<number>();
  let creatureId = $state('');
  let wearer = $state(false);
  let association = $state(false);
  let position = $state('');
  let distanceFeet = $state<number>();
  let unoccupied = $state(false);

  const stale = $derived(revision !== (participant ? participant.economy?.revision : encounter.revision));
  function openBind(source: BoundCallCandidate, reattest = false) {
    creatureId = reattest ? source.creatures[0].id : '';
    wearer = false;
    association = false;
    revision = encounter.revision;
    form = { mode: reattest ? 'reattest' : 'bind', source };
  }
  function openReattestation(source: BoundCreatureCall) {
    if (!source.creatureId || !source.creatureName || source.itemRevision === null) return;
    openBind({
      itemId: source.itemId, itemRevision: source.itemRevision, itemName: source.itemName,
      participantId: source.participantId, bearerName: '',
      creatures: [{ id: source.creatureId, name: source.creatureName }],
    }, true);
  }
  function openCall(mode: 'schedule' | 'place' | 'detach', source: BoundCreatureCall) {
    revision = participant ? participant.economy?.revision : encounter.revision;
    position = source.placement?.position ?? '';
    distanceFeet = source.placement?.distanceFeet;
    unoccupied = false;
    form = { mode, source };
  }
  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!form || busy || stale) return;
    const { mode, source } = form;
    let done = false;
    if ((mode === 'bind' || mode === 'reattest') && wearer && association) {
      done = await session.command(mode === 'reattest' ? 'reattestCreatureCall' : 'bindCreatureCall', {
        itemId: source.itemId, itemRevision: source.itemRevision, participantId: source.participantId,
        creatureId, wearerConfirmed: wearer, associationConfirmed: association,
      }, revision);
    } else if (mode === 'schedule' && participant) {
      done = await session.command('scheduleBoundCreatureCall', {
        itemId: source.itemId, itemRevision: source.itemRevision, participantId: participant.id,
      }, revision);
    } else if (mode === 'place' && distanceFeet !== undefined && unoccupied) {
      done = await session.command('placeBoundCreatureCall', {
        itemId: source.itemId, callId: source.callId,
        placement: { position: position.trim(), distanceFeet, unoccupied },
      }, revision);
    } else if (mode === 'detach') {
      done = await session.command('detachBoundCreatureCall', { itemId: source.itemId }, revision);
    }
    if (done) form = undefined;
  }
</script>

{#if calls.length || candidates.length}
  <section class="cb-stat-section" aria-label="Richiamo di creature legate">
    <h4>Richiamo di creature legate</h4>
    <ul class="cb-list">
      {#each candidates as source (source.itemId)}
        <li class="cb-actions">
          <span>{source.itemName} · {source.bearerName}</span>
          <button type="button" class="shell-button" disabled={busy} onclick={() => openBind(source)}>Associa creatura</button>
        </li>
      {/each}
      {#each calls as source (source.itemId)}
        <li class="cb-actions">
          <span>{source.itemName}{source.creatureName ? ' · ' + source.creatureName : ''} · {labels[source.state]}</span>
          {#if participant && source.canSchedule}
            <button type="button" class="shell-button"
              disabled={busy || !participant.economy?.pools?.some(pool => pool.id === 'action' && pool.available)}
              onclick={() => openCall('schedule', source)}>Richiama</button>
          {:else if !participant && source.callId && (source.state === 'scheduled' || source.state === 'awaitingPlacement')}
            <button type="button" class="shell-button" disabled={busy} onclick={() => openCall('place', source)}>Conferma collocazione</button>
          {/if}
          {#if !participant && source.canReattest}
            <button type="button" class="shell-button" disabled={busy} onclick={() => openReattestation(source)}>Rinnova attestazione</button>
          {/if}
          {#if !participant && source.state !== 'detached'}
            <button type="button" class="shell-button" disabled={busy} onclick={() => openCall('detach', source)}>Termina associazione</button>
          {/if}
        </li>
      {/each}
    </ul>
  </section>
{/if}

{#if form}
  <CompanionDialog title="Richiamo di una creatura legata" onclose={() => form = undefined}>
    <form class="narrative cb-form" onsubmit={submit}>
      <p>{form.source.itemName}</p>
      {#if form.mode === 'bind' || form.mode === 'reattest'}
        {#if form.mode === 'bind'}
          <label>Creatura
            <select bind:value={creatureId} required>
              <option value="" disabled>Scegli una creatura</option>
              {#each form.source.creatures as creature (creature.id)}
                <option value={creature.id}>{creature.name}</option>
              {/each}
            </select>
          </label>
        {:else}
          <p>{form.source.creatures[0].name}</p>
        {/if}
        <label><input type="checkbox" bind:checked={wearer} required /> Il personaggio indossa l’esemplare e ne soddisfa i requisiti.</label>
        <label><input type="checkbox" bind:checked={association} required /> Attesto che la creatura è già legata a questo esemplare.</label>
      {:else if form.mode === 'place'}
        <label>Posizione <input type="text" bind:value={position} required maxlength="200" /></label>
        <label>Distanza dal portatore (ft)
          <input type="number" min="0" max={form.source.rangeFeet} step="1" bind:value={distanceFeet} required />
        </label>
        <label><input type="checkbox" bind:checked={unoccupied} required /> Lo spazio è libero.</label>
      {:else if form.mode === 'schedule'}
        <p>Spendi un’azione. Il richiamo si attiva all’inizio del tuo prossimo turno effettivo.</p>
      {:else}
        <p>Confermi la rimozione del legame con questo esemplare?</p>
      {/if}
      {#if stale}<p role="status">Lo stato del combattimento è cambiato. Riapri la conferma.</p>{/if}
      <CombatCommandStatus {session} />
      <button type="submit" class="shell-button" disabled={busy || stale}>Conferma</button>
    </form>
  </CompanionDialog>
{/if}
