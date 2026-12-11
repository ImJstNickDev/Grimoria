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

  const title = $derived(choice.kind === 'place' ? 'Lancia Sfera infuocata'
    : choice.kind === 'move' ? 'Muovi la sfera' : 'Sfera infuocata a fine turno');
  const save = $derived(choice.kind === 'move' ? choice.sphere.save
    : choice.kind === 'end' ? choice.opportunity.save : undefined);
  const needsSave = $derived((choice.kind === 'move' && !!targetId)
    || (choice.kind === 'end' && distance !== undefined && distance <= choice.opportunity.radiusFeet));
  const limits = $derived(save?.damage.map(({ type, dice }) => ({ type, dice,
    minimum: Math.max(0, dice.count + dice.bonus), maximum: Math.max(0, dice.count * dice.sides + dice.bonus) })) ?? []);
  const targets = $derived((session.view?.active?.participants ?? []).filter(row => !row.dead
    && !row.magicSuppressedSummon?.length && (row.id !== participantId || save?.canTargetSource)));
  const stale = $derived(revision !== session.view?.active?.revision);
  const maxDistance = $derived(choice.kind === 'place' ? choice.rangeFeet : choice.kind === 'move' ? choice.sphere.movementFeet : 65535);
  const minDistance = $derived(choice.kind === 'move' ? 1 : 0);
  const ready = $derived(within(distance, minDistance, maxDistance) && (choice.kind === 'end' || !!position.trim())
    && (choice.kind !== 'place' || (unoccupied && verbal && (!choice.previous || replace)))
    && (!needsSave || (Number.isInteger(total) && limits.every((part, index) => within(damage[index], part.minimum, part.maximum)))));

  function within(value: number | undefined, minimum: number, maximum: number) {
    return value !== undefined && Number.isInteger(value) && value >= minimum && value <= maximum;
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!ready || stale) return;
    const result = needsSave ? { total, damage: limits.map((_, index) => damage[index]) } : undefined;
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
      <label class="shell-field">Totale fisico · {abilityLabels[save.ability]} CD {save.dc}
        <input type="number" step="1" bind:value={total} required />
      </label>
      {#each limits as part, index (index)}
        <NumberKeypad label={`${damageTypes[part.type]} · ${part.dice.count}d${part.dice.sides}${part.dice.bonus ? (part.dice.bonus > 0 ? '+' : '') + part.dice.bonus : ''}`}
          min={part.minimum} max={part.maximum} value={damage[index]} onchange={value => damage[index] = value} />
      {/each}
    {/if}
    <button class="shell-button shell-primary" disabled={session.busy || session.uncertain || stale || !ready}>
      {choice.kind === 'place' ? 'Registra lancio' : choice.kind === 'move' ? 'Registra movimento' : needsSave ? 'Registra tiro salvezza' : 'Registra fuori area'}
    </button>
  </form>
</CompanionDialog>
