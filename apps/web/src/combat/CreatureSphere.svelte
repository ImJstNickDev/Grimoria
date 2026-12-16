<script module lang="ts">
  import type { CombatParticipant, CreatureSphereEnd, CreatureSphereView } from './model';

  export type SphereChoice =
    | { kind: 'place'; actionId: string; visit: number; rangeFeet: number; previous: CombatParticipant['concentration'] }
    | { kind: 'move'; sphere: CreatureSphereView }
    | { kind: 'end'; opportunity: CreatureSphereEnd };
</script>

<script lang="ts">
  import { abilityLabels } from '../builder/labels';
  import { damageTypes } from '../game/hp-model';
  import { advantages } from '../narrative/rolls';
  import { combatError } from './api';
  import type { PhysicalSaveOffer } from './model';
  import CompanionDialog from '../game/runtime/CompanionDialog.svelte';
  import NumberKeypad from '../game/runtime/NumberKeypad.svelte';
  import CombatCommandStatus from './CombatCommandStatus.svelte';
  import type { CombatSession } from './session.svelte';

  let { choice, participantId, revision, session, onclose }: {
    choice: SphereChoice; participantId: string; revision: number | undefined;
    session: CombatSession; onclose: () => void;
  } = $props();
  let position = $state('');
  let distance = $state<number>();
  let unoccupied = $state(false);
  let verbal = $state(false);
  let replace = $state(false);
  let targetId = $state('');
  let total = $state<number>();
  let damage = $state<(number | undefined)[]>([]);
  let preview = $state<{participantId: string; offer: PhysicalSaveOffer}>();
  let previewError = $state('');

  const title = $derived(choice.kind === 'place' ? 'Lancia Sfera infuocata'
    : choice.kind === 'move' ? 'Muovi la sfera' : 'Sfera infuocata a fine turno');
  const save = $derived(choice.kind === 'move' ? choice.sphere.save
    : choice.kind === 'end' ? choice.opportunity.save : undefined);
  const saveTarget = $derived(choice.kind === 'move' ? targetId
    : choice.kind === 'end' && distance !== undefined && distance <= choice.opportunity.radiusFeet
      ? choice.opportunity.targetId : '');
  const needsSave = $derived(!!saveTarget);
  const offer = $derived(preview && preview.participantId === saveTarget ? preview.offer : undefined);
  const limits = $derived(save?.damage.map(({ type, dice }) => ({ type, dice,
    minimum: Math.max(0, dice.count + dice.bonus), maximum: Math.max(0, dice.count * dice.sides + dice.bonus) })) ?? []);
  const targets = $derived((session.view?.active?.participants ?? []).filter(row => !row.dead
    && !row.magicSuppressedSummon?.length && (row.id !== participantId || save?.canTargetSource)));
  const stale = $derived(revision !== session.view?.active?.revision);
  const maxDistance = $derived(choice.kind === 'place' ? choice.rangeFeet : choice.kind === 'move' ? choice.sphere.movementFeet : 65535);
  const minDistance = $derived(choice.kind === 'move' ? 1 : 0);
  const ready = $derived(within(distance, minDistance, maxDistance) && (choice.kind === 'end' || !!position.trim())
    && (choice.kind !== 'place' || (unoccupied && verbal && (!choice.previous || replace)))
    && (!needsSave || (offer && (offer.automaticFailure || Number.isInteger(total))
      && limits.every((part, index) => within(damage[index], part.minimum, part.maximum)))));

  $effect(() => {
    const current = session.view?.active, chosen = choice, target = saveTarget;
    preview = undefined;
    previewError = '';
    total = undefined;
    if (chosen.kind === 'place' || !target || !current
      || typeof current.revision !== 'number' || revision !== current.revision) return;
    const pending = new AbortController();
    const source = chosen.kind === 'move' ? {sphereConcentrationId: chosen.sphere.concentrationId}
      : {sphereOpportunityId: chosen.opportunity.id};
    void session.previewSaves(current.id, participantId, source, [target], current.revision, pending.signal)
      .then(reply => {
        if (!pending.signal.aborted) preview = reply.targets.find(row => row.participantId === target);
      })
      .catch(cause => {
        if (!pending.signal.aborted) previewError = combatError(cause, 'Impossibile verificare il tiro salvezza.');
      });
    return () => pending.abort();
  });

  function within(value: number | undefined, minimum: number, maximum: number) {
    return value !== undefined && Number.isInteger(value) && value >= minimum && value <= maximum;
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!ready || stale) return;
    const result = needsSave && offer ? { total: offer.automaticFailure ? undefined : total,
      expectedPhysicalDice: offer.physicalDice?.token, expectedMode: offer.mode,
      damage: limits.map((_, index) => damage[index]) } : undefined;
    const detail = { position: position.trim(), distanceFeet: distance };
    let saved: boolean;
    if (choice.kind === 'place') {
      saved = await session.command('creatureAction', { participantId, operation: 'useRecharge',
        actionId: choice.actionId, visit: choice.visit, confirmed: true, spherePlacement: { ...detail, unoccupied, verbal,
          expectedConcentrationId: choice.previous?.id ?? null, confirmReplacement: replace } }, revision);
    } else if (choice.kind === 'move') {
      saved = await session.command('moveCreatureSphere', { participantId, concentrationId: choice.sphere.concentrationId,
        visit: choice.sphere.visit, ...detail, ram: result ? { targetId, ...result } : undefined }, revision);
    } else {
      saved = await session.command('resolveCreatureSphereEnd', { opportunityId: choice.opportunity.id,
        distanceFeet: distance, result }, revision);
    }
    if (saved) onclose();
  }
</script>

<CompanionDialog {title} busy={session.busy} {onclose}>
  <CombatCommandStatus {session} onresolved={onclose} />
  {#if stale && !session.busy}<p class="shell-hint">L’incontro è cambiato. Riapri la sfera per usare lo stato aggiornato.</p>{/if}
  <form class="cb-form" onsubmit={submit}>
    {#if choice.kind === 'end'}
      <p class="shell-hint">{choice.opportunity.target} · {choice.opportunity.source} · {choice.opportunity.position}</p>
      <p class="shell-hint">Il tiro salvezza si applica entro {choice.opportunity.radiusFeet} piedi dalla sfera a fine turno.</p>
    {:else}
      {#if choice.kind === 'move'}<p class="shell-hint">Posizione attuale · {choice.sphere.position}</p>{/if}
      <label class="shell-field">{choice.kind === 'place' ? 'Posizione iniziale' : 'Posizione finale'}
        <input bind:value={position} maxlength="240" required />
      </label>
    {/if}
    <label class="shell-field">{choice.kind === 'place' ? 'Distanza dalla creatura, in piedi'
      : choice.kind === 'move' ? 'Distanza percorsa, in piedi' : 'Distanza del bersaglio dalla sfera, in piedi'}
      <input type="number" min={minDistance} max={maxDistance} step="1" bind:value={distance} required />
    </label>
    {#if choice.kind === 'place'}
      <label><input type="checkbox" bind:checked={unoccupied} /> Lo spazio è libero</label>
      <label><input type="checkbox" bind:checked={verbal} /> Componente verbale pronunciata</label>
      {#if choice.previous}<label><input type="checkbox" bind:checked={replace} /> Concludi la concentrazione su {choice.previous.name}</label>{/if}
    {:else if choice.kind === 'move'}
      <label class="shell-field">Creatura urtata
        <select bind:value={targetId}>
          <option value="">Nessuna</option>
          {#each targets as target (target.id)}<option value={target.id}>{target.name}</option>{/each}
        </select>
      </label>
    {/if}
    {#if needsSave && save}
      <p class="shell-hint">Tiro salvezza di {abilityLabels[save.ability]} · CD {save.dc}</p>
      {#if previewError}<p class="campaign-problem" role="alert">{previewError}</p>
      {:else if !offer && !stale}<p class="shell-hint" role="status">Verifica del tiro salvezza…</p>
      {:else if offer?.automaticFailure}<p>Fallimento automatico.</p>
      {:else if offer}
        <p class="shell-hint">{advantages[offer.mode]}
          {#each [...(offer.bonusDice ?? []), ...(offer.physicalDice?.dice ?? [])] as die}
            · {die.sign === 'subtract' ? '−' : '+'}{die.count}d{die.sides}
          {/each}
        </p>
        <label class="shell-field">Totale fisico
          <input type="number" step="1" bind:value={total} required />
        </label>
      {/if}
      {#each limits as part, index (index)}
        <NumberKeypad label={`${damageTypes[part.type]} · ${part.dice.count}d${part.dice.sides}${part.dice.bonus ? (part.dice.bonus > 0 ? '+' : '') + part.dice.bonus : ''}`}
          min={part.minimum} max={part.maximum} value={damage[index]} onchange={value => damage[index] = value} />
      {/each}
    {/if}
    <button class="shell-button shell-primary" disabled={session.busy || session.uncertain || stale || !ready}>
      {choice.kind === 'place' ? 'Registra lancio' : choice.kind === 'move' ? 'Registra movimento' : offer?.automaticFailure ? 'Registra fallimento' : needsSave ? 'Registra tiro salvezza' : 'Registra fuori area'}
    </button>
  </form>
</CompanionDialog>
