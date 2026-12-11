<script lang="ts">
  import CompanionDialog from '../game/runtime/CompanionDialog.svelte';
  import NumberKeypad from '../game/runtime/NumberKeypad.svelte';
  import CombatCommandStatus from './CombatCommandStatus.svelte';
  import type { CombatParticipant, Encounter, ShieldBashPending, ShieldBashSource } from './model';
  import type { CombatSession } from './session.svelte';

  let { encounter, participant, session }: {
    encounter: Encounter; participant: CombatParticipant; session: CombatSession;
  } = $props();
  let source = $state<ShieldBashSource>();
  let resolution = $state<ShieldBashPending>();
  let revision = $state<number>();
  let targetId = $state('');
  let attackNumber = $state<number | undefined>(1);
  let distanceFeet = $state<number>();
  let attested = $state(false);
  let paymentIndex = $state(0);
  let physicalSaveTotal = $state<number>();
  let bludgeoningTotal = $state<number>();
  let fireTotal = $state<number>();

  const ready = $derived(encounter.itemAttackReplacements?.available.filter(item => item.participantId === participant.id) ?? []);
  const pending = $derived(encounter.itemAttackReplacements?.pending.filter(row => row.participantId === participant.id) ?? []);
  const targets = $derived(encounter.participants.filter(member => member.id !== participant.id && !member.dead));
  const selectedTarget = $derived(encounter.participants.find(member => member.id === resolution?.targetId));
  const stale = $derived(revision !== encounter.revision);
  const busy = $derived(session.busy || session.uncertain);

  function within(value: number | undefined, min: number, max: number) {
    return value !== undefined && Number.isInteger(value) && value >= min && value <= max;
  }
  const canPrepare = $derived(attested && source && targetId && within(attackNumber, 1, 2147483647)
    && within(distanceFeet, 0, source.rangeFeet) && source.payments[paymentIndex]);
  const canResolve = $derived(resolution && selectedTarget && !selectedTarget.dead
    && (resolution.recordPhysicalSave ? within(physicalSaveTotal, -1000, 1000) : resolution.saveRecorded)
    && within(bludgeoningTotal, 3, 18) && within(fireTotal, 3, 18));

  function openSource(item: ShieldBashSource) {
    source = item;
    revision = encounter.revision;
    targetId = '';
    distanceFeet = undefined;
    attackNumber = 1;
    attested = false;
    paymentIndex = 0;
  }
  function openResolution(row: ShieldBashPending) {
    resolution = row;
    revision = encounter.revision;
    physicalSaveTotal = bludgeoningTotal = fireTotal = undefined;
  }
  function close() {
    source = resolution = undefined;
  }
  async function prepare(event: SubmitEvent) {
    event.preventDefault();
    if (!source || !canPrepare || stale || busy) return;
    const payment = source.payments[paymentIndex];
    if (await session.command('prepareShieldBash', {
      participantId: participant.id, targetId, itemId: source.itemId, itemRevision: source.itemRevision,
      attackNumber, distanceFeet, visibleTarget: true, shieldHeld: true, pool: payment.pool,
      recordedActionId: payment.recordedActionId ?? undefined,
    }, revision)) close();
  }
  async function resolve(event: SubmitEvent) {
    event.preventDefault();
    if (!resolution || !canResolve || stale || busy) return;
    if (await session.command('resolveShieldBash', {
      replacementId: resolution.id, physicalSaveTotal, bludgeoningTotal, fireTotal,
    }, revision)) close();
  }
</script>

{#if ready.length || pending.length}
  <section class="cb-stat-section" aria-label="Colpo di scudo">
    <h4>Colpo di scudo</h4>
    <ul class="cb-list">
      {#each ready as item (item.itemId)}
        <li class="cb-actions"><span>{item.name}</span>
          <button type="button" class="shell-button" disabled={busy || !targets.length}
            onclick={() => openSource(item)}>Sostituisci un attacco</button></li>
      {/each}
      {#each pending as row (row.id)}
        {@const target = encounter.participants.find(member => member.id === row.targetId)}
        {#if target && !target.dead}
          <li class="cb-actions"><span>{target.name} · TS Forza CD {row.dc}</span>
            {#if row.recordPhysicalSave || row.saveRecorded}
              <button type="button" class="shell-button" disabled={busy} onclick={() => openResolution(row)}>Registra danni</button>
            {:else}
              <span class="shell-hint">In attesa del tiro fisico</span>
            {/if}
          </li>
        {/if}
      {/each}
    </ul>
  </section>
{/if}

{#if source || resolution}
  <CompanionDialog title="Colpo di scudo" busy={session.busy} onclose={close}>
    <CombatCommandStatus {session} onresolved={close} />
    {#if stale && !busy}<p class="shell-hint">L’incontro è cambiato. Riapri il colpo di scudo per usare lo stato aggiornato.</p>{/if}
    {#if source}
      <form class="cb-form" onsubmit={prepare}>
        <p>{source.name} · TS Forza CD {source.dc}</p>
        <label class="shell-field">Bersaglio<select bind:value={targetId} required>
          <option value="">Seleziona un partecipante</option>
          {#each targets as target (target.id)}<option value={target.id}>{target.name}</option>{/each}
        </select></label>
        <label class="shell-field">Numero dell’attacco sostituito<input type="number" min="1" max="2147483647" step="1" bind:value={attackNumber} required /></label>
        <label class="shell-field">Distanza in piedi<input type="number" min="0" max={source.rangeFeet} step="1" bind:value={distanceFeet} required /></label>
        <label class="shell-field">Azione di Attacco<select bind:value={paymentIndex}>
          {#each source.payments as payment, index (payment.pool)}
            <option value={index}>{payment.pool === 'action' ? 'Azione' : 'Azione Impetuosa'}{payment.recordedActionId ? ' già registrata' : ''}</option>
          {/each}
        </select></label>
        <label><input type="checkbox" bind:checked={attested} /> Confermo il bersaglio visibile, lo scudo impugnato e l’attacco sostituito.</label>
        <button type="submit" class="shell-button" disabled={!canPrepare || stale || busy}>Registra il colpo</button>
      </form>
    {:else if resolution}
      <form class="cb-form" onsubmit={resolve}>
        <p>{selectedTarget?.name} · TS Forza CD {resolution.dc}</p>
        {#if resolution.recordPhysicalSave}
          <label class="shell-field">Totale fisico del tiro salvezza<input type="number" step="1" min="-1000" max="1000" bind:value={physicalSaveTotal} required /></label>
        {/if}
        <NumberKeypad label="Contundente · 3d6" min={3} max={18} value={bludgeoningTotal} onchange={value => bludgeoningTotal = value} />
        <NumberKeypad label="Fuoco · 3d6" min={3} max={18} value={fireTotal} onchange={value => fireTotal = value} />
        <button type="submit" class="shell-button" disabled={!canResolve || stale || busy}>Conferma l’esito</button>
      </form>
    {/if}
  </CompanionDialog>
{/if}
