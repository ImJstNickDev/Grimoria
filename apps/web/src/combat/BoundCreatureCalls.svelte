<script lang="ts">
  import CompanionDialog from '../game/runtime/CompanionDialog.svelte';
  import CombatCommandStatus from './CombatCommandStatus.svelte';
  import type { BoundCallCandidate, BoundCallState, BoundCallTransfer, BoundCreatureCall, CombatParticipant, Encounter } from './model';
  import type { CombatSession } from './session.svelte';

  let { encounter, session, participant }: {
    encounter: Encounter; session: CombatSession; participant?: CombatParticipant;
  } = $props();

  const labels: Record<BoundCallState, string> = {
    bound: 'Creatura presente', absent: 'Disponibile al richiamo', ready: 'Disponibile al richiamo',
    scheduled: 'Richiamo in attesa del prossimo turno',
    awaitingPlacement: 'Collocazione da confermare', arrived: 'Richiamo risolto',
    unavailable: 'Richiamo indisponibile', detached: 'Associazione terminata',
    dismissed: 'Creatura congedata', expired: 'Servizio scaduto', bearerDead: 'Portatore morto', creatureDead: 'Creatura morta',
  };
  const calls = $derived(encounter.boundCreatureCalls?.calls.filter(call =>
    !participant || participant.id === call.participantId) ?? []);
  const candidates = $derived(participant ? [] : encounter.boundCreatureCalls?.candidates ?? []);
  const transfers = $derived(participant ? [] : encounter.boundCreatureCalls?.transfers ?? []);
  const busy = $derived(session.busy || session.uncertain);

  let form = $state<{ mode: 'bind' | 'reattest'; source: BoundCallCandidate }
    | { mode: 'transfer'; source: BoundCallTransfer }
    | { mode: 'schedule' | 'place' | 'detach' | 'dismiss' | 'elapsed' | 'reform'; source: BoundCreatureCall }>();
  let revision = $state<number>();
  let creatureId = $state('');
  let wearer = $state(false);
  let association = $state(false);
  let controlConfirmed = $state(false);
  let position = $state('');
  let distanceFeet = $state<number>();
  let unoccupied = $state(false);
  let elapsedMinutes = $state<number>();
  let nextBearerTurn = $state<'' | 'waiting' | 'attestedElapsed'>('');
  let destinationConfirmed = $state(false);
  let reformedAtMinutes = $state<number>();
  let observedAtMinutes = $state<number>();
  let restoredHitPoints = $state<number>();
  const transferNeedsPlacement = $derived(form?.mode === 'transfer' && form.source.state === 'arrived'
    && (!form.source.service || (elapsedMinutes !== undefined && elapsedMinutes < form.source.service.durationMinutes)));

  const stale = $derived(revision !== (participant ? participant.economy?.revision : encounter.revision));
  function openBind(source: BoundCallCandidate, reattest = false) {
    creatureId = reattest ? source.creatures[0].id : '';
    wearer = false;
    association = false;
    controlConfirmed = false;
    revision = encounter.revision;
    form = { mode: reattest ? 'reattest' : 'bind', source };
  }
  function openReattestation(source: BoundCreatureCall) {
    if (!source.creatureId || !source.creatureName || source.itemRevision === null) return;
    openBind({
      itemId: source.itemId, itemRevision: source.itemRevision, itemName: source.itemName,
      participantId: source.participantId, bearerName: '',
      creatures: [{ id: source.creatureId, name: source.creatureName }],
      requiresControlConfirmation: source.requiresControlConfirmation,
    }, true);
  }
  function openCall(mode: 'schedule' | 'place' | 'detach' | 'dismiss' | 'elapsed' | 'reform', source: BoundCreatureCall) {
    revision = participant ? participant.economy?.revision : encounter.revision;
    position = source.placement?.position ?? '';
    distanceFeet = source.placement?.distanceFeet;
    unoccupied = false;
    elapsedMinutes = undefined;
    destinationConfirmed = false;
    reformedAtMinutes = undefined;
    observedAtMinutes = undefined;
    restoredHitPoints = undefined;
    form = { mode, source };
  }
  function openTransfer(source: BoundCallTransfer) {
    revision = encounter.revision;
    wearer = false;
    association = false;
    controlConfirmed = false;
    nextBearerTurn = '';
    elapsedMinutes = source.service?.elapsedMinutes;
    position = '';
    distanceFeet = undefined;
    unoccupied = false;
    form = { mode: 'transfer', source };
  }
  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!form || busy || stale) return;
    const { mode, source } = form;
    let done = false;
    if ((mode === 'bind' || mode === 'reattest') && wearer && association
      && (!source.requiresControlConfirmation || controlConfirmed)) {
      done = await session.command(mode === 'reattest' ? 'reattestCreatureCall' : 'bindCreatureCall', {
        itemId: source.itemId, itemRevision: source.itemRevision, participantId: source.participantId,
        creatureId, wearerConfirmed: wearer, associationConfirmed: association, controlConfirmed,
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
    } else if (mode === 'dismiss' && participant) {
      done = await session.command('dismissBoundCreatureCall', {
        itemId: source.itemId, itemRevision: source.itemRevision, participantId: participant.id, callId: source.callId,
      }, revision);
    } else if (mode === 'elapsed' && source.presence && elapsedMinutes !== undefined) {
      done = await session.command('attestBoundCreatureElapsedTime', {
        itemId: source.itemId, callId: source.presence.id, elapsedMinutes,
      }, revision);
    } else if (mode === 'reform' && source.reformation && destinationConfirmed
      && reformedAtMinutes !== undefined && observedAtMinutes !== undefined && restoredHitPoints !== undefined) {
      done = await session.command('attestBoundCreatureReformation', {
        itemId: source.itemId, episodeId: source.reformation.episodeId,
        destinationConfirmed, destinationLabel: source.reformation.destinationLabel,
        reformedAtMinutes, observedAtMinutes, hitPoints: restoredHitPoints,
      }, revision);
    } else if (mode === 'transfer' && wearer && association
      && (!source.requiresControlConfirmation || controlConfirmed)) {
      done = await session.command('transferBoundCreatureCall', {
        sourceEncounterId: source.sourceEncounterId, itemId: source.itemId,
        itemRevision: source.itemRevision, participantId: source.participantId,
        wearerConfirmed: wearer, associationConfirmed: association, controlConfirmed,
        nextBearerTurn: source.state === 'scheduled' ? nextBearerTurn : undefined,
        elapsedMinutes: source.service ? elapsedMinutes : undefined,
        placement: transferNeedsPlacement ? { position: position.trim(), distanceFeet, unoccupied } : undefined,
      }, revision);
    }
    if (done) form = undefined;
  }
</script>

{#if calls.length || candidates.length || transfers.length}
  <section class="cb-stat-section" aria-label="Richiamo di creature legate">
    <h4>Richiamo di creature legate</h4>
    <ul class="cb-list">
      {#each transfers as source (source.sourceEncounterId + source.itemId)}
        <li class="cb-actions">
          <span>{source.creatureName} · {source.sourceTitle}</span>
          <button type="button" class="shell-button" disabled={busy} onclick={() => openTransfer(source)}>Trasferisci il legame</button>
        </li>
      {/each}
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
          {#if participant && source.canDismiss}
            <button type="button" class="shell-button"
              disabled={busy || !participant.economy?.pools?.some(pool => pool.id === 'action' && pool.available)}
              onclick={() => openCall('dismiss', source)}>Congeda</button>
          {/if}
          {#if !participant && source.presence?.state === 'arrived'}
            <button type="button" class="shell-button" disabled={busy} onclick={() => openCall('elapsed', source)}>Registra il tempo trascorso</button>
          {/if}
          {#if !participant && source.reformation?.canAttest}
            <button type="button" class="shell-button" disabled={busy} onclick={() => openCall('reform', source)}>Attesta riformazione</button>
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
        {#if form.source.requiresControlConfirmation}
          <label><input type="checkbox" bind:checked={controlConfirmed} required /> Affido la creatura al portatore durante il servizio.</label>
        {/if}
      {:else if form.mode === 'transfer'}
        <p>{form.source.creatureName} · {form.source.sourceTitle}</p>
        <label><input type="checkbox" bind:checked={wearer} required /> Il portatore indossa ancora l’esemplare e ne soddisfa i requisiti.</label>
        <label><input type="checkbox" bind:checked={association} required /> Attesto che il legame con la stessa creatura è ancora valido.</label>
        {#if form.source.requiresControlConfirmation}
          <label><input type="checkbox" bind:checked={controlConfirmed} required /> Affido la creatura al portatore durante il servizio.</label>
        {/if}
        {#if form.source.state === 'scheduled'}
          <label>Turno successivo del portatore
            <select bind:value={nextBearerTurn} required>
              <option value="" disabled>Scegli lo stato del turno</option>
              <option value="waiting">È ancora da iniziare</option>
              <option value="attestedElapsed">Attesto che è già trascorso</option>
            </select>
          </label>
        {/if}
        {#if form.source.service}
          <label>Minuti complessivi di gioco dalla comparsa originaria
            <input type="number" min={form.source.service.elapsedMinutes} max="4294967295" step="1" bind:value={elapsedMinutes} required />
          </label>
          {#if elapsedMinutes !== undefined && elapsedMinutes >= form.source.service.durationMinutes}
            <p>Il servizio è scaduto. Il legame sarà trasferito con la creatura assente.</p>
          {/if}
        {/if}
        {#if transferNeedsPlacement}
          <label>Posizione <input type="text" bind:value={position} required maxlength="200" /></label>
          <label>Distanza dal portatore (ft)
            <input type="number" min="0" max={form.source.rangeFeet} step="1" bind:value={distanceFeet} required />
          </label>
          <label><input type="checkbox" bind:checked={unoccupied} required /> Lo spazio è libero.</label>
        {/if}
      {:else if form.mode === 'place'}
        <label>Posizione <input type="text" bind:value={position} required maxlength="200" /></label>
        <label>Distanza dal portatore (ft)
          <input type="number" min="0" max={form.source.rangeFeet} step="1" bind:value={distanceFeet} required />
        </label>
        <label><input type="checkbox" bind:checked={unoccupied} required /> Lo spazio è libero.</label>
      {:else if form.mode === 'schedule'}
        <p>Spendi un’azione. Il richiamo si attiva all’inizio del tuo prossimo turno effettivo.</p>
      {:else if form.mode === 'dismiss'}
        <p>Spendi un’azione e congeda la creatura.</p>
      {:else if form.mode === 'elapsed' && form.source.presence}
        <p>Minuti registrati {form.source.presence.elapsedMinutes} di {form.source.presence.durationMinutes}.</p>
        <label>Minuti complessivi di gioco dalla comparsa
          <input type="number" min={form.source.presence.elapsedMinutes + 1} max="4294967295" step="1" bind:value={elapsedMinutes} required />
        </label>
      {:else if form.mode === 'reform' && form.source.reformation}
        <label><input type="checkbox" bind:checked={destinationConfirmed} required />
          Attesto che la creatura si è riformata in {form.source.reformation.destinationLabel}.
        </label>
        <label>Minuti di gioco dalla morte alla riformazione
          <input type="number" min="0" max={form.source.reformation.withinMinutes} step="1" bind:value={reformedAtMinutes} required />
        </label>
        <label>Minuti di gioco dalla morte all’osservazione
          <input type="number" min={reformedAtMinutes ?? 0} max="4294967295" step="1" bind:value={observedAtMinutes} required />
        </label>
        <label>PF attuali scelti al tavolo
          <input type="number" min="1" max={form.source.reformation.maximumHitPoints ?? undefined} step="1" bind:value={restoredHitPoints} required />
        </label>
      {:else}
        <p>Confermi la rimozione del legame con questo esemplare?</p>
      {/if}
      {#if stale}<p role="status">Lo stato del combattimento è cambiato. Riapri la conferma.</p>{/if}
      <CombatCommandStatus {session} onresolved={() => form = undefined} />
      <button type="submit" class="shell-button" disabled={busy || stale}>Conferma</button>
    </form>
  </CompanionDialog>
{/if}
