<script lang="ts">
  import { tick } from 'svelte';
  import { newCommandId } from '../game/command';
  import CompanionDialog from '../game/runtime/CompanionDialog.svelte';
  import CompanionHealthDialog from '../game/runtime/CompanionHealthDialog.svelte';
  import DamageReactionPrompt from '../game/runtime/DamageReactionPrompt.svelte';
  import HitPointForm from '../game/HitPointForm.svelte';
  import { applyHitPoints, hitPointError, previewHitPoints, readHitPoints, uncertainHitPointResult } from '../game/hp-api';
  import type { DamageContextFields, DamageType, HitPointView, PreparedOperation } from '../game/hp-model';
  import Icon from '../ui/Icon.svelte';
  import { previewCreatureHp } from './api';
  import CombatCommandStatus from './CombatCommandStatus.svelte';
  import CreatureDamageResult from './CreatureDamageResult.svelte';
  import FiveFeetAttestation from './FiveFeetAttestation.svelte';
  import TypedHitFeats from './TypedHitFeats.svelte';
  import type { CombatParticipant, CreatureActionDamage, RetaliationAttackRoll, TypedHitChoice } from './model';
  import type { CombatSession } from './session.svelte';

  type HealthOperation = 'damage' | 'heal' | 'admin' | 'life';
  let { campaignId, participant, session, revision }: {
    campaignId: string; participant: CombatParticipant; session: CombatSession; revision: number;
  } = $props();

  let dialog = $state<HealthOperation>();
  let sheet = $state.raw<HitPointView>();
  let problem = $state('');
  let busy = $state(false);
  let reading = $state(false);
  let reason = $state('');
  let attempt = $state(0);
  let pending = $state.raw<{ operation: PreparedOperation; commandId: string; resultId?: string }>();
  let linked = $state.raw<CreatureActionDamage>();
  let attack = $state.raw<RetaliationAttackRoll>();
  let withinFiveFeet = $state<boolean>();
  let typedHitChoices = $state.raw<TypedHitChoice[]>([]);
  let typedHitReady = $state(true);
  const characterId = $derived(participant.characterId);
  const encounter = $derived(session.view?.active);
  const damageContext = $derived.by((): DamageContextFields | undefined => {
    if (characterId) return;
    const defenses = participant.statBlock?.defenses as Record<string, {qualifier?: string}[]> | undefined;
    if (!defenses) return;
    const qualifiers = new Set(Object.values(defenses).flatMap(rows => rows.map(row => row.qualifier)));
    return {
      sourceMagic: qualifiers.has('nonmagical'),
      silvered: qualifiers.has('nonmagicalAttackWithoutSilver'),
      adamantine: qualifiers.has('nonmagicalAttackWithoutAdamantine'),
      targetLight: qualifiers.has('targetInDimLightOrDarkness') || qualifiers.has('nonmagicalAttackInDimLightOrDarkness'),
    };
  });
  const readyDamage = $derived(encounter?.creatureActionDamage?.filter(result => result.targetId === participant.id) ?? []);
  const readyHits = $derived(encounter?.retaliationAttackRolls?.filter(roll => roll.targetId === participant.id) ?? []);
  const needsDistance = $derived(participant.creatureActions?.retaliationNeedsDistance === true);
  const attackNeedsDistance = $derived(needsDistance && !!attack && attack.retaliationEligible !== false && attack.withinFiveFeet == null);
  function damageName(result: CreatureActionDamage) {
    if (result.title) return result.title;
    const source = encounter?.participants.find(row => row.id === result.sourceId);
    const reaction = source?.creatureActions?.damageReaction;
    if (reaction?.id === result.actionId) return reaction.name;
    const action = source?.creatureActions?.legendary?.actions.find(row => row.id === result.actionId)
      ?? source?.creatureActions?.recharge.find(row => row.id === result.actionId);
    return action?.name ?? source?.name ?? 'Capacità della creatura';
  }
  const snapshot = $derived.by((): HitPointView | undefined => {
    if (characterId) return sheet;
    if (!session.view || !encounter || encounter.revision === undefined || participant.hp === undefined || !participant.maxHp) return;
    return {
      revision: encounter.revision, sessionId: session.view.sessionId, membershipEpoch: session.view.membershipEpoch,
      mode: participant.hpRules?.mode ?? 'automatic', defenses: participant.hpRules?.defenses,
      hitPoints: { current: participant.hp, maximum: participant.maxHp, temporary: participant.temporaryHp ?? 0 },
      life: { state: participant.dead ? 'finalized' : 'healthy', successes: 0, failures: 0 },
      capabilities: {
        editCurrent: true, editMaximum: true, editTemporary: true, configureRules: true, overrideDamage: true,
        applyDamage: !participant.dead, applyHealing: !participant.dead, grantTemporary: !participant.dead,
        recordDeathSave: false, correctDeathSaves: false,
      },
    };
  });

  $effect(() => {
    const character = characterId;
    void revision;
    void attempt;
    if (!character) return;
    const controller = new AbortController();
    reading = true;
    void readHitPoints(campaignId, character, controller.signal).then(result => {
      if (!controller.signal.aborted) {
        sheet = result;
        if (!pending) problem = '';
      }
    }).catch(error => {
      if (!controller.signal.aborted) {
        sheet = undefined;
        problem = hitPointError(error, 'Punti ferita della scheda non disponibili.');
      }
    }).finally(() => { if (!controller.signal.aborted) reading = false; });
    return () => controller.abort();
  });

  function preview(prepared: PreparedOperation, signal: AbortSignal) {
    if (characterId) return previewHitPoints(campaignId, characterId, prepared, signal);
    const linked = attack && typedHitChoices.length ? {
      attackRoll: {rollId: attack.rollId, revision: attack.revision},
      withinFiveFeet: attackNeedsDistance ? withinFiveFeet : undefined,
      typedHitFeats: typedHitChoices,
    } : undefined;
    return previewCreatureHp(campaignId, encounter!.id, participant.id, prepared, signal, linked);
  }

  async function submit(prepared: PreparedOperation, resultId?: string, linkedDistance?: boolean) {
    if (busy) return;
    if (characterId) {
      if (pending) return;
      await applySheet(prepared, newCommandId(), resultId);
      return;
    }
    if ((attackNeedsDistance && withinFiveFeet === undefined) || !typedHitReady) return;
    const applied = await session.command('creatureHp', { participantId: participant.id, operation: prepared.operation,
      creatureActionResultId: resultId, attackRoll: attack ? {rollId: attack.rollId, revision: attack.revision} : undefined,
      typedHitFeats: typedHitChoices.length ? typedHitChoices : undefined,
      withinFiveFeet: attackNeedsDistance ? withinFiveFeet : linkedDistance }, prepared.revision);
    if (applied) close();
  }

  async function applySheet(prepared: PreparedOperation, commandId: string, resultId?: string) {
    if (!characterId || busy) return;
    busy = true;
    problem = '';
    try {
      await applyHitPoints(campaignId, characterId, prepared, new AbortController().signal, commandId, undefined, resultId);
      pending = undefined;
      close();
      if (resultId) await session.refresh(true);
    } catch (error) {
      pending = uncertainHitPointResult(error) ? { operation: prepared, commandId, resultId } : undefined;
      problem = pending ? 'L’esito va verificato. Puoi inviare di nuovo lo stesso comando.' : hitPointError(error, 'Operazione sui punti ferita non riuscita.');
    } finally {
      busy = false;
      attempt++;
    }
  }

  function close() {
    dialog = undefined; linked = undefined; attack = undefined; withinFiveFeet = undefined;
    typedHitChoices = []; typedHitReady = true;
  }
  async function switchToAdministration() { close(); await tick(); dialog = 'admin'; }
</script>

<div class="cb-health">
  <dl aria-label="Dati vitali">
    <div><dt>Punti ferita</dt><dd>{snapshot?.hitPoints.current ?? participant.hp ?? '—'} <span>/ {snapshot?.hitPoints.maximum ?? participant.maxHp ?? '—'}</span></dd></div>
    {#if (snapshot?.hitPoints.temporary ?? participant.temporaryHp ?? 0) > 0}
      <div><dt>Temporanei</dt><dd>{snapshot?.hitPoints.temporary ?? participant.temporaryHp}</dd></div>
    {/if}
    {#if participant.armorClass != null}<div><dt>Classe Armatura</dt><dd>{participant.armorClass}</dd></div>{/if}
  </dl>
  <div class="cb-actions">
    {#if snapshot?.capabilities.applyDamage}
      <button type="button" class="shell-button" disabled={reading || session.busy} onclick={() => dialog = 'damage'}><Icon name="damage-generic" size={18} /> Registra danno</button>
    {/if}
    {#if snapshot?.capabilities.applyHealing}
      <button type="button" class="shell-button" disabled={reading || session.busy} onclick={() => dialog = 'heal'}><Icon name="heart" size={16} /> Registra cura</button>
    {/if}
    {#if snapshot}<button type="button" class="shell-button" disabled={reading || session.busy} onclick={() => dialog = 'admin'}>Correggi PF</button>{/if}
    {#if !characterId}<button type="button" class="shell-button" disabled={session.busy}
      onclick={() => { reason = ''; dialog = 'life'; }}>{participant.dead ? 'Correggi stato vitale' : 'Stato vitale'}</button>{/if}
  </div>
  {#if characterId && snapshot?.sessionId}
    <DamageReactionPrompt target={{campaignId, characterId}} revision={snapshot.revision}
      membershipEpoch={snapshot.membershipEpoch} canCancel={snapshot.capabilities.overrideDamage}
      onchange={() => attempt++} />
  {/if}
  {#if participant.dead}<small class="shell-hint">Morto</small>{/if}
  {#if !dialog && problem}<p class="shell-alert" role="alert">{problem}</p>{/if}
</div>

{#if snapshot?.capabilities.applyDamage && readyDamage.length}
  <ul class="cb-list">
    {#each readyDamage as result (result.id)}
      <li><button type="button" class="shell-button" disabled={busy || session.busy || session.uncertain || !!pending}
        onclick={() => { linked = result; problem = ''; }}>Danno · {damageName(result)}</button></li>
    {/each}
  </ul>
{/if}

{#if snapshot?.capabilities.applyDamage && readyHits.length}
  <ul class="cb-list">
    {#each readyHits as roll (roll.rollId)}
      <li><button type="button" class="shell-button" disabled={busy || session.busy || session.uncertain}
        onclick={() => { attack = roll; dialog = 'damage'; problem = ''; }}>Danno · {roll.label} · {encounter?.participants.find(row => row.id === roll.attackerId)?.name}</button></li>
    {/each}
  </ul>
{/if}

{#snippet attackEvidence(parts: {type: DamageType; amount: number}[], original: boolean)}
  {#if attackNeedsDistance}<FiveFeetAttestation bind:value={withinFiveFeet} />{/if}
  {#if attack?.typedHitFeats?.length}
    <TypedHitFeats feats={attack.typedHitFeats} {parts} {original} critical={attack.critical}
      onchange={(choices, ready) => { typedHitChoices = choices; typedHitReady = ready; }} />
  {/if}
{/snippet}

{#snippet recovery()}
  {#if !characterId}<CombatCommandStatus {session} onresolved={close} />{/if}
  {#if pending}
    <button class="shell-button" type="button" disabled={busy} onclick={() => pending && applySheet(pending.operation, pending.commandId, pending.resultId)}>Verifica l’operazione</button>
  {/if}
{/snippet}

{#if snapshot && linked}
  <CreatureDamageResult entry={linked} name={damageName(linked)} {snapshot} busy={busy || session.busy || !!pending}
    {damageContext} {needsDistance} {problem} {recovery} onclose={close} {preview} {submit} />
{:else if snapshot && (dialog === 'damage' || dialog === 'heal')}
  <CompanionHealthDialog {snapshot} {damageContext} initial={dialog} subject={participant.name} busy={busy || session.busy}
    recordedAttack={attack ? {critical: attack.critical, attackSource: attack.attackSource ?? undefined} : undefined}
    evidence={attack ? attackEvidence : undefined}
    evidenceKey={JSON.stringify([attack?.rollId, attack?.revision, withinFiveFeet, typedHitChoices])}
    evidenceReady={typedHitReady && (!attackNeedsDistance || withinFiveFeet !== undefined)}
    reactionTarget={characterId ? {campaignId, characterId} : undefined} onReactionChanged={() => attempt++}
    checking={reading} {problem} {recovery} onclose={close} onadmin={switchToAdministration} {preview} {submit} />
{:else if snapshot && dialog === 'admin'}
  <CompanionDialog title="Correggi punti ferita" busy={busy || session.busy} onclose={close}>
    <p class="cb-dialog-context">{participant.name}</p>
    {@render recovery()}
    <HitPointForm {snapshot} administrativeOnly disabled={busy || reading || session.busy || session.uncertain || !!pending} {problem} {preview} {submit} />
  </CompanionDialog>
{:else if dialog === 'life'}
  <CompanionDialog title="Stato vitale" busy={session.busy} onclose={close}>
    <CombatCommandStatus {session} onresolved={close} />
    <form class="cb-form" onsubmit={async event => {
      event.preventDefault();
      if (await session.command('creatureLife', {participantId: participant.id, dead: !participant.dead, reason: reason.trim()})) close();
    }}>
      <p class="cb-dialog-context">{participant.name}</p>
      <label class="shell-field">Motivazione <input required maxlength="200" bind:value={reason} /></label>
      <button class="shell-button shell-primary" disabled={session.busy || session.uncertain || !reason.trim()}>
        {participant.dead ? 'Revoca lo stato di morte' : 'Registra la morte'}
      </button>
    </form>
  </CompanionDialog>
{/if}

<style>
  .cb-health { border-block: 1px solid var(--border); padding-block: .75rem; }
  dl { display: flex; flex-wrap: wrap; column-gap: clamp(1.25rem, 3vw, 2rem); row-gap: .6rem; margin: 0 0 .45rem; }
  dt { color: var(--muted); font-size: .79rem; }
  dd { margin: 0; font: 600 1.65rem/1.2 var(--sans); font-variant-numeric: tabular-nums; }
  dd span { color: var(--muted); font-size: .92rem; }
</style>
