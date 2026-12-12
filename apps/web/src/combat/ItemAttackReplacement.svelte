<script lang="ts">
  import { advantages } from '../narrative/rolls';
  import { abilityLabels } from '../builder/labels';
  import { damageTypes } from '../game/hp-model';
  import CompanionDialog from '../game/runtime/CompanionDialog.svelte';
  import NumberKeypad from '../game/runtime/NumberKeypad.svelte';
  import CombatCommandStatus from './CombatCommandStatus.svelte';
  import type { CombatParticipant, Encounter, ItemReplacementPending, ItemReplacementSource } from './model';
  import type { CombatSession } from './session.svelte';

  let { encounter, participant, session }: {
    encounter: Encounter; participant: CombatParticipant; session: CombatSession;
  } = $props();
  let source = $state<ItemReplacementSource>();
  let resolution = $state<ItemReplacementPending>();
  let revision = $state<number>();
  let targetId = $state('');
  let attackNumber = $state<number | undefined>(1);
  let attackCount = $state<number | undefined>(1);
  let distanceFeet = $state<number>();
  let attested = $state(false);
  let paymentIndex = $state(0);
  let physicalSaveTotal = $state<number>();
  let damageTotals = $state<(number | undefined)[]>([]);

  const ready = $derived(encounter.itemAttackReplacements?.available.filter(item => item.participantId === participant.id) ?? []);
  const pending = $derived(encounter.itemAttackReplacements?.pending.filter(row => row.participantId === participant.id) ?? []);
  const targets = $derived(encounter.participants.filter(member => member.id !== participant.id && !member.dead));
  const selectedTarget = $derived(encounter.participants.find(member => member.id === resolution?.targetId));
  const stale = $derived(revision !== encounter.revision);
  const busy = $derived(session.busy || session.uncertain);
  const automaticFailure = $derived(resolution?.physicalSaveOffer?.automaticFailure === true);
  const saveSucceeded = $derived(resolution?.recordPhysicalSave
    ? automaticFailure ? false : physicalSaveTotal === undefined ? null : physicalSaveTotal >= resolution.dc
    : resolution?.recordedSaveSucceeded ?? null);
  const needsDamage = $derived(saveSucceeded !== null && (!saveSucceeded || resolution?.successDamage === 'half'));
  const limits = $derived((resolution?.damage ?? []).map(({type,dice}) => ({
    type, count:dice.count, sides:dice.sides, bonus:dice.bonus,
    min:Math.max(0,dice.count+dice.bonus), max:Math.max(0,dice.count*dice.sides+dice.bonus),
  })));

  function within(value: number | undefined, min: number, max: number) {
    return value !== undefined && Number.isInteger(value) && value >= min && value <= max;
  }
  const canPrepare = $derived(attested && source && targetId && within(attackCount, 1, 2147483647)
    && within(attackNumber, 1, attackCount ?? 0)
    && within(distanceFeet, 0, source.rangeFeet) && source.payments[paymentIndex]);
  const canResolve = $derived(resolution && selectedTarget && !selectedTarget.dead
    && (resolution.recordPhysicalSave ? automaticFailure || within(physicalSaveTotal, -1000, 1000) : saveSucceeded !== null)
    && (!needsDamage || limits.every((part,index) => within(damageTotals[index], part.min, part.max))));

  function openSource(item: ItemReplacementSource) {
    source = item;
    revision = encounter.revision;
    targetId = '';
    distanceFeet = undefined;
    attackNumber = 1;
    attackCount = 1;
    attested = false;
    paymentIndex = 0;
  }
  function openResolution(row: ItemReplacementPending) {
    resolution = row;
    revision = encounter.revision;
    physicalSaveTotal = undefined;
    damageTotals = [];
  }
  function close() {
    source = resolution = undefined;
  }
  async function prepare(event: SubmitEvent) {
    event.preventDefault();
    if (!source || !canPrepare || stale || busy) return;
    const payment = source.payments[paymentIndex];
    if (await session.command('prepareItemAttackReplacement', {
      participantId: participant.id, targetId, itemId: source.itemId, itemRevision: source.itemRevision,
      attackNumber, attestedAttackCount: attackCount, distanceFeet,
      visibleTarget: true, presence: source.presence, pool: payment.pool,
      recordedActionId: payment.recordedActionId ?? undefined,
    }, revision)) close();
  }
  async function resolve(event: SubmitEvent) {
    event.preventDefault();
    if (!resolution || !canResolve || stale || busy) return;
    if (await session.command('resolveItemAttackReplacement', {
      replacementId: resolution.id, physicalSaveTotal: automaticFailure ? undefined : physicalSaveTotal,
      expectedPhysicalDice: resolution.physicalSaveOffer?.physicalDice?.token,
      expectedMode: resolution.physicalSaveOffer?.mode, damageTotals: needsDamage ? [...damageTotals] : [],
    }, revision)) close();
  }
</script>

{#if ready.length || pending.length}
  <section class="cb-stat-section" aria-label="Attacco sostitutivo">
    <h4>Attacco sostitutivo</h4>
    <ul class="cb-list">
      {#each ready as item (item.itemId)}
        <li class="cb-actions"><span>{item.name}</span>
          <button type="button" class="shell-button" disabled={busy || !targets.length}
            onclick={() => openSource(item)}>Sostituisci un attacco</button></li>
      {/each}
      {#each pending as row (row.id)}
        {@const target = encounter.participants.find(member => member.id === row.targetId)}
        {#if target && !target.dead}
          <li class="cb-actions"><span>{target.name} · TS {abilityLabels[row.saveAbility]} CD {row.dc}</span>
            {#if row.recordPhysicalSave || row.recordedSaveSucceeded !== null}
              <button type="button" class="shell-button" disabled={busy} onclick={() => openResolution(row)}>Registra esito</button>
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
  <CompanionDialog title="Attacco sostitutivo" busy={session.busy} onclose={close}>
    <CombatCommandStatus {session} onresolved={close} />
    {#if stale && !busy}<p class="shell-hint">L’incontro è cambiato. Riapri l’attacco sostitutivo per usare lo stato aggiornato.</p>{/if}
    {#if source}
      <form class="cb-form" onsubmit={prepare}>
        <p>{source.name} · TS {abilityLabels[source.saveAbility]} CD {source.dc}</p>
        <label class="shell-field">Bersaglio<select bind:value={targetId} required>
          <option value="">Seleziona un partecipante</option>
          {#each targets as target (target.id)}<option value={target.id}>{target.name}</option>{/each}
        </select></label>
        <label class="shell-field">Attacchi ammessi dall’azione<input type="number" min="1" max="2147483647" step="1" bind:value={attackCount} required /></label>
        <label class="shell-field">Numero dell’attacco sostituito<input type="number" min="1" max={attackCount} step="1" bind:value={attackNumber} required /></label>
        <label class="shell-field">Distanza in piedi<input type="number" min="0" max={source.rangeFeet} step="1" bind:value={distanceFeet} required /></label>
        <label class="shell-field">Azione di Attacco<select bind:value={paymentIndex}>
          {#each source.payments as payment, index (payment.pool)}
            <option value={index}>{payment.pool === 'action' ? 'Azione' : 'Azione Impetuosa'}{payment.recordedActionId ? ' già registrata' : ''}</option>
          {/each}
        </select></label>
        <label><input type="checkbox" bind:checked={attested} /> Confermo che il portatore vede il bersaglio e {source.presence === 'held' ? 'impugna' : 'indossa'} l’oggetto. Confermo gli attacchi ammessi al tavolo.</label>
        <button type="submit" class="shell-button" disabled={!canPrepare || stale || busy}>Registra l’attacco</button>
      </form>
    {:else if resolution}
      <form class="cb-form" onsubmit={resolve}>
        <p>{selectedTarget?.name} · TS {abilityLabels[resolution.saveAbility]} CD {resolution.dc}</p>
        {#if resolution.recordPhysicalSave}
          {@const offer = resolution.physicalSaveOffer}
          {#if offer?.automaticFailure}<small>Fallimento automatico previsto.</small>
          {:else if offer}
            <small>{advantages[offer.mode]}
              {#each [...(offer.bonusDice ?? []), ...(offer.physicalDice?.dice ?? [])] as die}
                · {die.sign === 'subtract' ? '−' : '+'}{die.count}d{die.sides}
              {/each}
            </small>
          {/if}
          {#if !automaticFailure}
            <label class="shell-field">Totale fisico del tiro salvezza<input type="number" step="1" min="-1000" max="1000" bind:value={physicalSaveTotal} required /></label>
          {/if}
        {:else if resolution.recordedAutomaticFailure}
          <small>Fallimento automatico confermato in RTDungeon.</small>
        {/if}
        {#if needsDamage}
          {#each limits as part, index (part.type)}
            <NumberKeypad label={`${damageTypes[part.type]} · ${part.count}d${part.sides}${part.bonus === 0 ? '' : part.bonus > 0 ? '+' + part.bonus : part.bonus}`}
              min={part.min} max={part.max} value={damageTotals[index]} onchange={value => damageTotals[index] = value} />
          {/each}
        {:else if saveSucceeded}
          <p>Il tiro salvezza riuscito annulla il danno.</p>
        {/if}
        <button type="submit" class="shell-button" disabled={!canResolve || stale || busy}>Conferma l’esito</button>
      </form>
    {/if}
  </CompanionDialog>
{/if}
