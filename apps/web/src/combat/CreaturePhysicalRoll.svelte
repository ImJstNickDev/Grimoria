<script lang="ts">
  import { combatError } from './api';
  import { advantages } from '../narrative/rolls';
  import { damageTypes } from '../game/hp-model';
  import CompanionDialog from '../game/runtime/CompanionDialog.svelte';
  import NumberKeypad from '../game/runtime/NumberKeypad.svelte';
  import CombatCommandStatus from './CombatCommandStatus.svelte';
  import FiveFeetAttestation from './FiveFeetAttestation.svelte';
  import CreatureActionConcentration, { type ActionConcentration } from './CreatureActionConcentration.svelte';
  import type { CreatureAttackMode, CreatureDamageDice, CreatureGrappleAttack, CreaturePhysicalAttack,
    CreaturePhysicalSave, CreaturePhysicalWeb, CreatureSize, PhysicalSaveOffer } from './model';
  import type { CombatSession } from './session.svelte';
  import { movementText } from './presentation';

  type PhysicalChoice =
    | { kind: 'attack'; id: string; name: string; windowId?: string; visit?: number; rangeFeet?: number; rule: CreaturePhysicalAttack;
        grapple?: CreatureGrappleAttack; temporaryHitPoints?: number; healingRoll?: {count: number; sides: number} }
    | { kind: 'disruption'; id: string; name: string; windowId: string; damage: CreatureDamageDice[] }
    | { kind: 'save'; id: string; name: string; visit: number; rule: CreaturePhysicalSave; spell: boolean }
    | { kind: 'web'; id: string; name: string; visit: number; rule: CreaturePhysicalWeb; spell: boolean }
    | { kind: 'damageReaction'; id: string; name: string; radiusFeet: number; eligibleTargets: string[];
        rule: CreaturePhysicalSave; conditionOnFailure?: {name: string; rounds: number} | null };

  let { choice, participantId, revision, temporaryHp, previousFocus, session, onclose }: {
    choice: PhysicalChoice; participantId: string; revision?: number; temporaryHp: number;
    previousFocus?: { id: string; name: string };
    session: CombatSession; onclose: () => void;
  } = $props();

  let targetId = $state('');
  let firstDie = $state<number>();
  let secondDie = $state<number>();
  let distanceFeet = $state<number>();
  let withinFiveFeet = $state<boolean>();
  let tableAdvantage = $state(false);
  let tableDisadvantage = $state(false);
  let attackMode = $state<CreatureAttackMode>();
  let attackModeError = $state('');
  let targetSize = $state<CreatureSize | ''>('');
  const sizes: Record<CreatureSize, string> = {
    tiny: 'Minuscola', small: 'Piccola', medium: 'Media', large: 'Grande', huge: 'Enorme', gargantuan: 'Mastodontica',
  };
  let outcome = $state('');
  let damage = $state<(number | undefined)[]>([]);
  let targets = $state<string[]>([]);
  let areaConfirmed = $state(false);
  let saves = $state<Record<string, number | undefined>>({});
  let offers = $state<Record<string, PhysicalSaveOffer>>({});
  let offersLoading = $state(false);
  let offersError = $state('');
  let replaceTemporary = $state(false);
  let healingTotal = $state<number>();
  let concentration = $state<ActionConcentration | null>();
  const abilities = {str: 'Forza', dex: 'Destrezza', con: 'Costituzione', int: 'Intelligenza', wis: 'Saggezza', cha: 'Carisma'};
  const participants = $derived((session.view?.active?.participants ?? []).filter(p => !p.dead
    && (choice.kind === 'damageReaction' ? choice.eligibleTargets.includes(p.id)
      : (p.id !== participantId || (choice.kind === 'save' && choice.rule.canTargetSource))
        && (choice.kind !== 'disruption' || p.grapples?.some(grapple => grapple.holderId === participantId)))));
  const independentAttack = $derived(choice.kind === 'attack' && choice.rangeFeet !== undefined && !choice.windowId);
  const hasHelp = $derived(independentAttack && session.view?.active?.help?.some(help =>
    help.allies.includes(participantId) && help.scope.kind === 'attack' && help.scope.target === targetId));
  const modeRequired = $derived((choice.kind === 'attack' || choice.kind === 'web') && !!targetId
    && (hasHelp || session.view?.active?.participants.find(row => row.id === participantId)?.typedHitAttackDisadvantage
      || participants.find(row => row.id === targetId)?.typedHitAttacksAgainstAdvantage));
  const circumstances = $derived({
    withinFiveFeet: distanceFeet === undefined ? withinFiveFeet : distanceFeet <= 5,
    advantage: tableAdvantage, disadvantage: tableDisadvantage,
  });
  const natural = $derived.by(() => {
    if (!modeRequired) return firstDie;
    if (!attackMode || !within(firstDie, 1, 20)) return undefined;
    if (attackMode.dice === 1) return firstDie;
    if (!within(secondDie, 1, 20)) return undefined;
    return attackMode.mode === 'advantage' ? Math.max(firstDie!, secondDie!) : Math.min(firstDie!, secondDie!);
  });
  const selectedSize = $derived.by(() => {
    const size = participants.find(row => row.id === targetId)?.statBlock?.size;
    return typeof size === 'string' && Object.hasOwn(sizes, size) ? size : undefined;
  });
  const hit = $derived(natural !== 1 && (natural === 20 || outcome === 'hit' || outcome === 'critical'));
  const critical = $derived(hit && (natural === 20 || outcome === 'critical'));
  const needsDamage = $derived(choice.kind === 'save' || choice.kind === 'damageReaction' || choice.kind === 'disruption' || (choice.kind === 'attack' && hit));
  const stale = $derived(revision !== session.view?.active?.revision);
  const limits = $derived((choice.kind === 'web' ? [] : choice.kind === 'disruption' ? choice.damage : choice.rule.damage).map(({type, dice}) => {
    const count = dice.count * (choice.kind === 'attack' && critical ? 2 : 1);
    return { type, count, sides: dice.sides, bonus: dice.bonus,
      minimum: Math.max(0, count + dice.bonus), maximum: Math.max(0, count * dice.sides + dice.bonus) };
  }));
  function within(value: number | undefined, minimum: number, maximum: number) {
    return value !== undefined && Number.isInteger(value) && value >= minimum && value <= maximum;
  }
  $effect(() => {
    const current = session.view?.active;
    const target = targetId;
    const table = circumstances;
    attackMode = undefined;
    attackModeError = '';
    if (!modeRequired || !target || !current || current.revision === undefined || revision !== current.revision) return;
    const request = new AbortController();
    void session.previewAttackMode(current.id, participantId, target, table, independentAttack, current.revision, request.signal).then(result => {
      if (!request.signal.aborted) attackMode = result;
    }).catch(cause => {
      if (!request.signal.aborted) attackModeError = combatError(cause, 'Impossibile verificare la modalità del tiro.');
    });
    return () => request.abort();
  });
  $effect(() => {
    const current = session.view?.active, chosen = choice, selected = [...targets];
    if ((chosen.kind !== 'save' && chosen.kind !== 'damageReaction') || !selected.length
      || !current || typeof current.revision !== 'number' || revision !== current.revision) {
      offers = {};
      if (revision !== current?.revision) saves = {};
      offersLoading = false;
      offersError = '';
      return;
    }
    const pending = new AbortController();
    offersLoading = true;
    offersError = '';
    const source = chosen.kind === 'save' ? {actionId: chosen.id} : {reactionOpportunityId: chosen.id};
    void session.previewSaves(current.id, participantId, source, selected, current.revision, pending.signal)
      .then(reply => {
        if (pending.signal.aborted) return;
        const next = Object.fromEntries(reply.targets.map(row => [row.participantId, row.offer]));
        for (const id of selected) {
          const prior = offers[id];
          if (prior && (prior.physicalDice?.token !== next[id]?.physicalDice?.token
            || prior.mode !== next[id]?.mode || prior.automaticFailure !== next[id]?.automaticFailure)) saves[id] = undefined;
        }
        offers = next;
      })
      .catch(cause => {
        if (!pending.signal.aborted) offersError = combatError(cause, 'Impossibile verificare i dadi del tiro.');
      })
      .finally(() => { if (!pending.signal.aborted) offersLoading = false; });
    return () => pending.abort();
  });

  const ready = $derived(
    (!needsDamage || limits.every((part, index) => within(damage[index], part.minimum, part.maximum))) &&
    (choice.kind === 'disruption' ? !!targetId : choice.kind !== 'save' && choice.kind !== 'damageReaction'
      ? !!targetId && within(natural, 1, 20) && (natural === 1 || natural === 20 || !!outcome)
        && (choice.kind !== 'attack' || !choice.healingRoll
          || within(healingTotal, choice.healingRoll.count, choice.healingRoll.count * choice.healingRoll.sides))
        && (choice.kind !== 'attack' || !choice.grapple
          || (within(distanceFeet, 0, choice.grapple.rangeFeet) && (!hit || !!selectedSize || !!targetSize)))
        && (choice.kind !== 'attack' || choice.rangeFeet === undefined || within(distanceFeet, 0, choice.rangeFeet))
      : targets.length > 0 && targets.every(id => offers[id]?.automaticFailure
        || (saves[id] !== undefined && Number.isInteger(saves[id])))
        && !offersLoading && !offersError && targets.every(id => offers[id])
        && (choice.kind !== 'damageReaction' || areaConfirmed))
  );

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!ready || stale || concentration === null) return;
    const physicalSave = {
      targets: targets.map(id => ({ targetParticipantId: id,
        total: offers[id]?.automaticFailure ? undefined : saves[id],
        expectedPhysicalDice: offers[id]?.physicalDice?.token, expectedMode: offers[id]?.mode })),
      damage: limits.map((_, index) => damage[index]),
    };
    if (choice.kind === 'damageReaction') {
      if (await session.command('resolveDamageReaction', {
        participantId, opportunityId: choice.id, areaConfirmed, physicalSave,
      }, revision)) onclose();
      return;
    }
    const modeEvidence = modeRequired && attackMode ? {
      expectedMode: attackMode.mode, dice: attackMode.dice === 2 ? [firstDie, secondDie] : [firstDie], circumstances,
    } : undefined;
    const attack = {targetParticipantId: targetId, natural, hit, critical, modeEvidence,
      damage: hit ? limits.map((_, index) => damage[index]) : []};
    const grapplePlacement = choice.kind === 'attack' && choice.grapple
      ? {distanceFeet, targetSize: targetSize || undefined} : undefined;
    const payload = choice.kind === 'attack' ? choice.windowId ? {
      operation: 'useLegendary', actionId: choice.id, windowId: choice.windowId, replaceTemporary, healingTotal,
      physicalAttack: attack, grapplePlacement,
    } : choice.rangeFeet !== undefined ? {
      operation: 'usePhysicalAttack', actionId: choice.id, visit: choice.visit, distanceFeet, physicalAttack: attack,
      expectedHelpId: attackMode?.helpId ?? undefined,
    } : {
      operation: 'useGrappleAttack', visit: choice.visit, physicalAttack: attack, grapplePlacement,
    } : choice.kind === 'disruption' ? {
      operation: 'useLegendary', actionId: choice.id, windowId: choice.windowId,
      concentrationDisruption: {targetParticipantId: targetId, damage: limits.map((_, index) => damage[index])},
    } : choice.kind === 'web' ? {
      operation: 'useRecharge', actionId: choice.id, visit: choice.visit,
      physicalWeb: {targetParticipantId: targetId, natural, hit, modeEvidence},
    } : {
      operation: 'useRecharge', actionId: choice.id, visit: choice.visit, confirmed: true,
      physicalSave,
    };
    if (await session.command('creatureAction', {participantId, ...payload, concentration}, revision)) onclose();
  }
</script>

<CompanionDialog title={choice.name} busy={session.busy} {onclose}>
  <CombatCommandStatus {session} onresolved={onclose} />
  {#if stale && !session.busy}<p class="shell-hint">L’incontro è cambiato. Riapri la capacità per usare lo stato aggiornato.</p>{/if}
  <form class="cb-form" onsubmit={submit}>
    {#if choice.kind !== 'save' && choice.kind !== 'damageReaction'}
      {#if choice.kind !== 'disruption'}
        <p>{choice.kind === 'attack' ? choice.rule.name : 'Attacco della ragnatela'} · Bonus della fonte {choice.rule.modifier >= 0 ? '+' : ''}{choice.rule.modifier}</p>
      {/if}
      <label class="shell-field">{choice.kind === 'disruption' ? 'Bersaglio afferrato' : 'Bersaglio'}<select bind:value={targetId} required
        onchange={() => { targetSize = ''; firstDie = undefined; secondDie = undefined; outcome = ''; }}>
        <option value="">Seleziona un partecipante</option>
        {#each participants as target (target.id)}<option value={target.id}>{target.name}</option>{/each}
      </select></label>
      {#if choice.kind === 'attack' && choice.rangeFeet !== undefined}
        <label class="shell-field">Distanza al tavolo, in piedi
          <input type="number" min="0" max={choice.rangeFeet} step="1" bind:value={distanceFeet} required />
        </label>
      {:else if choice.kind === 'attack' && choice.grapple}
        <label class="shell-field">Distanza al tavolo, in piedi
          <input type="number" min="0" max={choice.grapple.rangeFeet} step="1" bind:value={distanceFeet} required />
        </label>
        {#if targetId && !selectedSize}
          <label class="shell-field">Taglia attestata
            <select bind:value={targetSize} required={hit}>
              <option value="">Seleziona la taglia</option>
              {#each Object.entries(sizes) as [size, label]}<option value={size}>{label}</option>{/each}
            </select>
          </label>
        {/if}
      {/if}
      {#if choice.kind !== 'disruption'}
        {#if modeRequired}
          {#if attackMode?.helpId}<p>Vantaggio da Aiutare.</p>{/if}
          {#if choice.kind === 'web' || (choice.kind === 'attack' && choice.rangeFeet === undefined && !choice.grapple)}
            <FiveFeetAttestation bind:value={withinFiveFeet} />
          {/if}
          <label><input type="checkbox" bind:checked={tableAdvantage} /> Vantaggio attestato al tavolo</label>
          <label><input type="checkbox" bind:checked={tableDisadvantage} /> Svantaggio attestato al tavolo</label>
          {#if attackModeError}<p class="shell-alert" role="alert">{attackModeError}</p>
          {:else if attackMode}<p role="status">{advantages[attackMode.mode]} · {attackMode.dice} d20</p>
          {:else}<p role="status">Verifica della modalità del tiro</p>{/if}
        {/if}
        <NumberKeypad label={attackMode?.dice === 2 ? 'Primo d20 fisico' : 'Faccia del d20 fisico usata'}
          min={1} max={20} value={firstDie} onchange={value => firstDie = value} />
        {#if modeRequired && attackMode?.dice === 2}
          <NumberKeypad label="Secondo d20 fisico" min={1} max={20} value={secondDie} onchange={value => secondDie = value} />
          {#if natural !== undefined}<p>Faccia applicabile {natural}</p>{/if}
        {/if}
        {#if natural === 1 || natural === 20}
          <p>{natural === 1 ? 'Mancato' : 'Colpo critico'}</p>
        {:else}
          <label class="shell-field">Esito al tavolo<select bind:value={outcome}>
            <option value="">Seleziona l’esito</option><option value="miss">Mancato</option>
            <option value="hit">Colpito</option>{#if choice.kind === 'attack'}<option value="critical">Colpo critico</option>{/if}
          </select></label>
        {/if}
        {#if choice.kind === 'attack' && choice.healingRoll}
          <NumberKeypad label="Totale fisico di guarigione" min={choice.healingRoll.count}
            max={choice.healingRoll.count * choice.healingRoll.sides} value={healingTotal} onchange={value => healingTotal = value} />
        {/if}
        {#if choice.kind === 'attack' && choice.temporaryHitPoints && temporaryHp > 0}
          <label><input type="checkbox" bind:checked={replaceTemporary} /> Sostituisci i {temporaryHp} PF temporanei con {choice.temporaryHitPoints}</label>
        {/if}
      {/if}
    {:else}
      <fieldset>
        <legend>Tiro salvezza di {abilities[choice.rule.ability]} con CD {choice.rule.dc}</legend>
        {#each participants as target (target.id)}
          <label><input type="checkbox" bind:group={targets} value={target.id} /> {target.name}</label>
          {#if targets.includes(target.id)}
            {@const offer = offers[target.id]}
            {#if offer?.automaticFailure}<small>Fallimento automatico previsto.</small>
            {:else if offer}
              <small>{advantages[offer.mode]}
                {#each [...(offer.bonusDice ?? []), ...(offer.physicalDice?.dice ?? [])] as die}
                  · {die.sign === 'subtract' ? '−' : '+'}{die.count}d{die.sides}
                {/each}
              </small>
            {/if}
            {#if !offer?.automaticFailure}
              <label class="shell-field">Totale fisico di {target.name}<input type="number" step="1"
                disabled={offersLoading || !offer} bind:value={saves[target.id]} /></label>
            {/if}
          {/if}
        {/each}
      </fieldset>
      {#if offersError}<p class="campaign-problem" role="alert">{offersError}</p>{/if}
      {#if choice.kind === 'damageReaction'}
        {#if choice.conditionOnFailure}
          <p>Chi fallisce riceve la condizione {choice.conditionOnFailure.name} per {choice.conditionOnFailure.rounds} round</p>
        {/if}
        <label><input type="checkbox" bind:checked={areaConfirmed} />
          Ho incluso tutte le creature coinvolte entro {movementText(choice.radiusFeet)} al momento del danno</label>
      {/if}
    {/if}
    {#if needsDamage}
      {#each limits as part, index}
        <NumberKeypad label={`${damageTypes[part.type]} · ${part.count}d${part.sides}${part.bonus === 0 ? '' : part.bonus > 0 ? '+' + part.bonus : part.bonus}`}
          min={part.minimum} max={part.maximum} value={damage[index]} onchange={value => damage[index] = value} />
      {/each}
    {/if}
    {#if (choice.kind === 'attack' && !choice.grapple && choice.rangeFeet === undefined) || ((choice.kind === 'web' || choice.kind === 'save') && !choice.spell)}
      <CreatureActionConcentration previous={previousFocus} onvalue={value => concentration = value} />
    {/if}
    <button class="shell-button shell-primary" disabled={session.busy || session.uncertain || stale || !ready || concentration === null}>Registra esito</button>
  </form>
</CompanionDialog>
