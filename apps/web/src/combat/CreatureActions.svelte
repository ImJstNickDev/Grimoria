<script lang="ts">
  import type { ComponentProps } from 'svelte';
  import CompanionDialog from '../game/runtime/CompanionDialog.svelte';
  import NumberKeypad from '../game/runtime/NumberKeypad.svelte';
  import CombatCommandStatus from './CombatCommandStatus.svelte';
  import CreatureActionConcentration, { type ActionConcentration } from './CreatureActionConcentration.svelte';
  import CreatureLairClairvoyance from './CreatureLairClairvoyance.svelte';
  import CreaturePhysicalRoll from './CreaturePhysicalRoll.svelte';
  import CreatureSphere, { type SphereChoice } from './CreatureSphere.svelte';
  import type { CombatParticipant, CreatureActionView } from './model';
  import type { CombatSession } from './session.svelte';

  let { participantId, actions, session, temporaryHp = 0 }: {
    participantId: string; actions: CreatureActionView; session: CombatSession; temporaryHp?: number;
  } = $props();
  type Dialog =
    | { kind: 'rollRecharge'; id: string; name: string; minimum: number; visit: number }
    | { kind: 'correctRecharge'; id: string; name: string; maximum: number }
    | { kind: 'attestState'; id: string; name: string }
    | { kind: 'recover'; name: string }
    | { kind: 'useRecharge'; id: string; name: string; visit: number; confirmed: boolean }
    | { kind: 'useLegendary'; id: string; name: string; windowId: string;
        healingRoll?: { count: number; sides: number }; temporaryHitPoints?: number; requireConcentration?: boolean;
        requiresRayTarget?: boolean }
    | { kind: 'recordPhaseTime'; name: string }
    | { kind: 'correctLegendary'; name: string }
    | { kind: 'setLair'; name: string };
  let dialog = $state<Dialog>();
  let phasePlacements = $state<{ position: string; distanceFeet: number | undefined; unoccupied: boolean }[]>();
  let sphere = $state<SphereChoice>();
  let physical = $state<ComponentProps<typeof CreaturePhysicalRoll>['choice']>();
  let revision = $state<number>();
  let face = $state<number>();
  let remaining = $state<number>();
  let enabled = $state(false);
  let rest = $state<'short' | 'long'>('long');
  let minutes = $state<number>();
  const recoveryLabels = {shortRest:'Riposo breve', longRest:'Riposo lungo', shortOrLongRest:'Riposo breve o lungo'};
  const canRecover = $derived(actions.recharge.some(action => action.recovery && action.remaining < action.maximum) || actions.phase?.used);
  let inLair = $state(false);
  let reason = $state('');
  let unlockAction = $state('');
  let reopenWindow = $state(false);
  let replaceTemporary = $state(false);
  let rayTarget = $state('');
  let previousFocus = $state<CombatParticipant['concentration']>();
  let concentration = $state<ActionConcentration | null>();
  const spentWindow = $derived(actions.legendary?.spentWindowId);
  const usedOptions = $derived(actions.legendary?.actions.filter(row => row.usedThisCycle) ?? []);
  const writing = $derived(session.busy || session.uncertain);
  const phaseSummon = $derived(actions.phase?.summon);

  const damageReaction = $derived(actions.damageReaction);
  const damageOpportunity = $derived(damageReaction?.opportunity);

  async function summonPhase(event: SubmitEvent) {
    event.preventDefault();
    if (!phasePlacements) return;
    if (await session.command('summonPhase', { participantId, placements: phasePlacements })) phasePlacements = undefined;
  }

  function open(next: Dialog) {
    revision = session.view?.active?.revision;
    dialog = next;
    face = undefined;
    remaining = next.kind === 'correctRecharge' ? actions.recharge.find(action => action.id === next.id)?.remaining : actions.legendary?.remaining;
    minutes = undefined;
    reason = '';
    unlockAction = '';
    reopenWindow = false;
    replaceTemporary = false;
    rayTarget = '';
    previousFocus = session.view?.active?.participants.find(row => row.id === participantId)?.concentration;
    concentration = next.kind === 'useRecharge' || (next.kind === 'useLegendary' && next.requireConcentration) ? null : undefined;
  }
  function close() { dialog = undefined; }
  function openPhysical(choice: ComponentProps<typeof CreaturePhysicalRoll>['choice']) {
    revision = session.view?.active?.revision;
    previousFocus = session.view?.active?.participants.find(row => row.id === participantId)?.concentration;
    physical = choice;
  }
  function apply(operation: string, detail: object, expectedRevision?: number) {
    return session.command('creatureAction', { participantId, operation, ...detail }, expectedRevision);
  }
  async function submit(event: SubmitEvent) {
    event.preventDefault();
    const current = dialog;
    if (!current || concentration === null) return;
    const payload = current.kind === 'rollRecharge' ? { actionId: current.id, visit: current.visit, face }
      : current.kind === 'correctRecharge' ? { actionId: current.id, remaining, reason: reason.trim() }
      : current.kind === 'attestState' ? { stateId: current.id, active: enabled, reason: reason.trim() }
      : current.kind === 'recover' ? { rest }
      : current.kind === 'useRecharge' ? { actionId: current.id, visit: current.visit, confirmed: current.confirmed, concentration }
      : current.kind === 'useLegendary' ? { actionId: current.id, windowId: current.windowId, healingTotal: face,
          replaceTemporary, concentration, rayTarget: current.requiresRayTarget ? rayTarget : undefined }
      : current.kind === 'recordPhaseTime' ? { elapsedMinutes: minutes }
      : current.kind === 'correctLegendary' ? { remaining, reason: reason.trim(), unlockActionId: unlockAction || undefined,
        reopenWindowId: reopenWindow ? spentWindow : undefined }
      : { inLair, reason: reason.trim() };
    if (await apply(current.kind, payload, revision)) close();
  }
</script>

{#if actions.lairClairvoyance}
  <CreatureLairClairvoyance {participantId} {session} />
{/if}

{#if actions.grapple?.canUse && actions.visit !== null}
  {@const grapple = actions.grapple}
  <button type="button" class="shell-button" disabled={writing}
    onclick={() => openPhysical({ kind: 'attack', id: 'grapple-attack', name: grapple.rule.name,
      visit: actions.visit!, rule: grapple.rule, grapple })}>Registra {grapple.rule.name}</button>
{/if}

{#if damageReaction && damageOpportunity?.canUse}
  <section class="cb-rule-group" aria-label="Reazione al danno">
    <button type="button" class="shell-button" disabled={writing}
      onclick={() => openPhysical({ kind: 'damageReaction', id: damageOpportunity.id, name: damageReaction.name,
        radiusFeet: damageOpportunity.radiusFeet, eligibleTargets: damageOpportunity.eligibleTargets,
        rule: damageOpportunity.physicalSave, conditionOnFailure: damageOpportunity.conditionOnFailure })}>{damageReaction.name}</button>
  </section>
{/if}

{#if actions.physicalAttacks?.length}
  <section class="cb-stat-section" aria-label="Attacchi della creatura">
    <h4>Attacchi della creatura</h4>
    <ul class="cb-list">
      {#each actions.physicalAttacks as action (action.id)}
        <li>
          <strong>{action.rule.name}</strong>
          {#if action.canUse && actions.visit !== null}
            {@const visit = actions.visit}
            <button type="button" class="shell-button" disabled={writing}
              onclick={() => openPhysical({ kind: 'attack', id: action.id, name: action.rule.name,
                visit, rangeFeet: action.rangeFeet, rule: action.rule })}>Registra attacco</button>
          {/if}
        </li>
      {/each}
    </ul>
  </section>
{/if}

{#if actions.recharge.length}
  <section class="cb-stat-section" aria-label="Ricariche della creatura">
    <h4>Ricariche della creatura</h4>
    <ul class="cb-list">
      {#each actions.recharge as action (action.id)}
        <li>
          <strong>{action.name}</strong>
          <p class="shell-hint">{action.maximum > 1 ? `${action.remaining} / ${action.maximum} usi` : action.ready ? 'Disponibile' : 'Da ricaricare'}
            {#if action.minimum !== null} · d6 {action.minimum}{action.minimum < 6 ? '–6' : ''}{/if}
            {#if action.recovery} · {recoveryLabels[action.recovery]}{/if}
            {#if action.lastRoll !== null} · Ultimo risultato {action.lastRoll}{/if}
          </p>
          <div class="cb-actions">
            {#if action.canUse}
              <button type="button" class="shell-button" disabled={writing}
                onclick={() => {
                  if (action.spherePlacementRangeFeet && actions.visit !== null) {
                    revision = session.view?.active?.revision;
                    sphere = { kind: 'place', actionId: action.id, visit: actions.visit, rangeFeet: action.spherePlacementRangeFeet,
                      previous: session.view?.active?.participants.find(row => row.id === participantId)?.concentration };
                  } else if (action.physicalSave && actions.visit !== null) {
                    openPhysical({ kind: 'save', id: action.id, name: action.name, visit: actions.visit, rule: action.physicalSave, spell: action.attestation === 'cast' });
                  } else if (action.physicalWeb && actions.visit !== null) {
                    openPhysical({ kind: 'web', id: action.id, name: action.name, visit: actions.visit, rule: action.physicalWeb, spell: action.attestation === 'cast' });
                  } else void apply('useRecharge', { actionId: action.id, visit: actions.visit, confirmed: action.attestation !== null });
                }}>{action.physicalSave ? 'Registra tiri salvezza' : action.physicalWeb ? 'Registra attacco' : action.attestation === 'cast' ? 'Registra lancio' : action.attestation === 'failedSave' ? 'Usa dopo il tiro fallito' : 'Registra uso'}</button>
              {#if actions.visit !== null && !action.physicalSave && !action.physicalWeb && action.attestation !== 'cast'}
                <button type="button" class="shell-button shell-plain" disabled={writing}
                  onclick={() => open({ kind: 'useRecharge', id: action.id, name: action.name, visit: actions.visit!, confirmed: action.attestation !== null })}>
                  Registra uso e concentrazione
                </button>
              {/if}
            {/if}
            {#if action.canRoll && actions.visit !== null && action.minimum !== null}
              <button type="button" class="shell-button" disabled={writing}
                onclick={() => open({ kind: 'rollRecharge', id: action.id, name: action.name, minimum: action.minimum!, visit: actions.visit! })}>Registra d6</button>
            {/if}
            <button type="button" class="shell-button shell-plain" disabled={writing}
              aria-label={'Correggi la ricarica di ' + action.name}
              onclick={() => open({ kind: 'correctRecharge', id: action.id, name: 'Correggi ricarica', maximum: action.maximum })}>Correggi</button>
          </div>
        </li>
      {/each}
    </ul>
  </section>
{/if}

{#if actions.legendary}
  {@const legendary = actions.legendary}
  <section class="cb-stat-section" aria-label="Usi leggendari">
    <h4>Usi leggendari</h4>
    <p class="shell-hint">{legendary.remaining} / {legendary.maximum} usi disponibili{legendary.inLair ? ' · Nella tana' : ''}</p>
    <ul class="cb-list">
      {#each legendary.actions as action (action.id)}
        <li>
          <strong>{action.name}</strong> · {action.cost} {action.cost === 1 ? 'uso' : 'usi'}{action.mythic ? ' · Mitica' : ''}
          {#if action.canUse}
            <button type="button" class="shell-button" disabled={writing} aria-label={'Registra ' + action.name}
              onclick={() => {
                if (action.disruptGrappledConcentration && legendary.windowId) {
                  openPhysical({kind: 'disruption', id: action.id, name: action.name, windowId: legendary.windowId,
                    damage: action.disruptGrappledConcentration});
                } else if (action.physicalAttack && legendary.windowId) {
                  openPhysical({kind: 'attack', id: action.id, name: action.name, windowId: legendary.windowId,
                    rule: action.physicalAttack, grapple: action.grapple ?? undefined, temporaryHitPoints: action.temporaryHitPoints ?? undefined,
                    healingRoll: action.healingRoll ?? undefined});
                } else if ((action.healingRoll || action.temporaryHitPoints || action.requiresRayTarget) && legendary.windowId) {
                  open({ kind: 'useLegendary', id: action.id, name: action.name, windowId: legendary.windowId,
                    healingRoll: action.healingRoll ?? undefined, temporaryHitPoints: action.temporaryHitPoints ?? undefined,
                    requiresRayTarget: action.requiresRayTarget });
                } else void apply('useLegendary', { actionId: action.id, windowId: legendary.windowId });
              }}>Registra</button>
            {#if legendary.windowId && !action.physicalAttack && !action.healingRoll && !action.temporaryHitPoints && !action.disruptGrappledConcentration && !action.requiresRayTarget}
              <button type="button" class="shell-button shell-plain" disabled={writing}
                onclick={() => open({ kind: 'useLegendary', id: action.id, name: action.name,
                  windowId: legendary.windowId!, requireConcentration: true })}>Registra uso e concentrazione</button>
            {/if}
          {/if}
        </li>
      {/each}
    </ul>
    <div class="cb-actions">
      <button type="button" class="shell-button shell-plain" disabled={writing}
        onclick={() => open({ kind: 'correctLegendary', name: 'Correggi usi leggendari' })}>Correggi saldo</button>
      {#if legendary.hasLair}
        <button type="button" class="shell-button shell-plain" disabled={writing}
          onclick={() => { inLair = legendary.inLair; open({ kind: 'setLair', name: 'Contesto della tana' }); }}>Contesto della tana</button>
      {/if}
    </div>
  </section>
{/if}

{#if sphere}
  <CreatureSphere choice={sphere} {participantId} {revision} {session} onclose={() => sphere = undefined} />
{/if}

{#if physical}
  <CreaturePhysicalRoll choice={physical} {participantId} {revision} {temporaryHp} {session} {previousFocus} onclose={() => physical = undefined} />
{/if}

{#if actions.phase}
  {@const phase = actions.phase}
  <section class="cb-stat-section" aria-label="Fase della creatura">
    <h4>{phase.name}</h4>
    <p class="shell-hint">{phase.active ? 'In corso' : phase.used ? 'Conclusa' : 'Disponibile al prossimo azzeramento per danno'}</p>
    {#if phase.active && phase.maximumMinutes !== null}
      <button type="button" class="shell-button" disabled={writing}
        onclick={() => open({ kind: 'recordPhaseTime', name: 'Tempo trascorso dall’inizio della fase' })}>Registra tempo trascorso</button>
    {/if}
    {#if phaseSummon}
      <button type="button" class="shell-button" disabled={writing}
        onclick={() => { phasePlacements = phaseSummon.names.map(() => ({ position: '', distanceFeet: undefined, unoccupied: false })); }}>
        Colloca le creature evocate
      </button>
    {/if}
  </section>
{/if}
{#if phasePlacements && phaseSummon}
  <CompanionDialog title="Evocazioni della fase" busy={session.busy} onclose={() => phasePlacements = undefined}>
    <form class="cb-form" onsubmit={summonPhase}>
      {#each phasePlacements as placement, index}
        <fieldset>
          <legend>{phaseSummon.names[index]}</legend>
          <label class="shell-field">Posizione <input bind:value={placement.position} maxlength="240" required /></label>
          <label class="shell-field">Distanza in piedi
            <input type="number" min="0" max={phaseSummon.rangeFeet} bind:value={placement.distanceFeet} required />
          </label>
          <label><input type="checkbox" bind:checked={placement.unoccupied} required /> Lo spazio è libero</label>
        </fieldset>
      {/each}
      <button type="submit" class="shell-button shell-primary" disabled={writing}>Evoca</button>
      <CombatCommandStatus {session} />
    </form>
  </CompanionDialog>
{/if}
{#each actions.states as state (state.id)}
  <button type="button" class="shell-button" disabled={writing} aria-pressed={state.active}
    onclick={() => { enabled = state.active; open({ kind: 'attestState', id: state.id, name: state.label }); }}>{state.label}</button>
{/each}
{#if canRecover}
  <button type="button" class="shell-button" disabled={writing}
    onclick={() => open({ kind: 'recover', name: 'Registra riposo della creatura' })}>Registra riposo</button>
{/if}

{#if dialog}
  <CompanionDialog title={dialog.name} busy={session.busy} onclose={close}>
    <CombatCommandStatus {session} onresolved={close} />
    {#if revision !== session.view?.active?.revision && !writing}
      <p class="shell-hint">L’incontro è cambiato. Chiudi e riapri il comando dallo stato aggiornato.</p>
    {/if}
    <form class="cb-form" onsubmit={submit}>
      {#if dialog.kind === 'rollRecharge'}
        <NumberKeypad label="Risultato fisico del d6" min={1} max={6} value={face} onchange={value => face = value} />
      {:else if dialog.kind === 'useRecharge' || dialog.kind === 'useLegendary'}
        {#if dialog.kind === 'useLegendary' && dialog.requiresRayTarget}
          <label class="shell-field">Bersaglio del raggio<select bind:value={rayTarget} required>
            <option value="">Seleziona un bersaglio</option>
            {#each (session.view?.active?.participants ?? []).filter(row => row.id !== participantId && !row.dead && !row.magicSuppressedSummon?.length) as row (row.id)}
              <option value={row.id}>{row.name}</option>
            {/each}
          </select></label>
        {/if}
        {#if dialog.kind === 'useLegendary' && dialog.healingRoll}
          <NumberKeypad label={`Totale fisico di ${dialog.healingRoll.count}d${dialog.healingRoll.sides}`}
            min={dialog.healingRoll.count} max={dialog.healingRoll.count * dialog.healingRoll.sides}
            value={face} onchange={value => face = value} />
        {/if}
        {#if dialog.kind === 'useLegendary' && dialog.temporaryHitPoints}
          <p>Assegna {dialog.temporaryHitPoints} PF temporanei fino all’inizio del prossimo turno.</p>
          {#if temporaryHp > 0}
            <label><input type="checkbox" bind:checked={replaceTemporary} /> Sostituisci i {temporaryHp} PF temporanei attuali</label>
          {/if}
        {/if}
        <CreatureActionConcentration previous={previousFocus} required={dialog.kind === 'useRecharge' || dialog.requireConcentration}
          onvalue={value => concentration = value} />
      {:else}
        {#if dialog.kind === 'correctRecharge'}
          <NumberKeypad label="Usi rimanenti" min={0} max={dialog.maximum} value={remaining} onchange={value => remaining = value} />
        {:else if dialog.kind === 'attestState'}
          <label><input type="checkbox" bind:checked={enabled} /> Stato attivo</label>
        {:else if dialog.kind === 'recover'}
          <label class="shell-field">Riposo completato<select bind:value={rest}>
            <option value="short">Riposo breve</option><option value="long">Riposo lungo</option>
          </select></label>
        {:else if dialog.kind === 'recordPhaseTime'}
          <NumberKeypad label="Minuti trascorsi" min={(actions.phase?.elapsedMinutes ?? 0)+1} max={1440}
            value={minutes} onchange={value => minutes = value} />
        {:else if dialog.kind === 'correctLegendary'}
          <NumberKeypad label="Usi rimanenti" min={0} max={actions.legendary?.maximum ?? 0}
            value={remaining} onchange={value => remaining = value} />
          {#if usedOptions.length}
            <label class="shell-field">Sblocca una scelta per questo giro<select bind:value={unlockAction}>
              <option value="">Mantieni i limiti individuali</option>
              {#each usedOptions as action (action.id)}<option value={action.id}>{action.name}</option>{/each}
            </select></label>
          {/if}
          {#if spentWindow}<label><input type="checkbox" bind:checked={reopenWindow} /> Ripristina l’uso in questa finestra</label>{/if}
        {:else}
          <label><input type="checkbox" bind:checked={inLair} /> La creatura è nella sua tana</label>
        {/if}
        {#if dialog.kind !== 'recover' && dialog.kind !== 'recordPhaseTime'}
          <label class="shell-field">Motivo<input maxlength="500" required bind:value={reason} /></label>
        {/if}
      {/if}
      <button type="submit" class="shell-button shell-primary" disabled={writing || concentration === null || revision !== session.view?.active?.revision
        || (dialog.kind === 'useLegendary' ? Boolean(dialog.healingRoll && face === undefined || dialog.requiresRayTarget && !rayTarget)
          : dialog.kind === 'useRecharge' ? false : dialog.kind === 'rollRecharge' ? face === undefined : (dialog.kind !== 'recover' && dialog.kind !== 'recordPhaseTime' && !reason.trim())
          || ((dialog.kind === 'correctLegendary' || dialog.kind === 'correctRecharge') && remaining === undefined)
          || (dialog.kind === 'recordPhaseTime' && minutes === undefined))}>Conferma</button>
    </form>
  </CompanionDialog>
{/if}
