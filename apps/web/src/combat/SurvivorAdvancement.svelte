<script lang="ts">
  import { tick } from 'svelte';
  import CompanionDialog from '../game/runtime/CompanionDialog.svelte';
  import CombatCommandStatus from './CombatCommandStatus.svelte';
  import type { CombatParticipant } from './model';
  import type { CombatSession } from './session.svelte';

  let { participant, session }: { participant: CombatParticipant; session: CombatSession } = $props();

  type Offer = {
    encounterId: string;
    revision: number;
    participantId: string;
    reference: NonNullable<CombatParticipant['reference']>;
    expectedLevel: 1 | 2;
    sides: number;
  };

  let opened = $state.raw<Offer>();
  let face = $state<number>();
  let heading = $state<HTMLHeadingElement>();
  const headingId = $props.id();
  const advancement = $derived(participant.survivorAdvancement);
  const encounter = $derived(session.view?.active);
  const busy = $derived(session.busy || session.uncertain);
  const offer = $derived.by((): Offer | undefined => {
    const reference = participant.reference;
    if (!session.view?.sessionId || session.view.mechanicsSuspended
      || !encounter || encounter.phase === 'concluded' || encounter.revision === undefined
      || !encounter.participants.some(member => member.id === participant.id)
      || participant.kind === 'character' || participant.characterId || participant.summonId
      || participant.transformedObject || participant.dead || participant.magicSuppressedSummon?.length
      || !reference?.releaseId || !reference.entryId || !Number.isSafeInteger(reference.revision) || reference.revision < 1
      || !advancement || (advancement.level !== 1 && advancement.level !== 2)
      || !Number.isSafeInteger(advancement.hitDice.sides) || advancement.hitDice.sides < 2) return;
    return {
      encounterId: encounter.id, revision: encounter.revision, participantId: participant.id,
      reference: { releaseId: reference.releaseId, entryId: reference.entryId, revision: reference.revision },
      expectedLevel: advancement.level, sides: advancement.hitDice.sides,
    };
  });
  const stale = $derived(!!opened && (!offer || offer.encounterId !== opened.encounterId
    || offer.revision !== opened.revision || offer.participantId !== opened.participantId
    || offer.expectedLevel !== opened.expectedLevel || offer.sides !== opened.sides
    || offer.reference.releaseId !== opened.reference.releaseId || offer.reference.entryId !== opened.reference.entryId
    || offer.reference.revision !== opened.reference.revision));
  const ready = $derived(!!opened && face !== undefined && Number.isSafeInteger(face) && face >= 1 && face <= opened.sides);

  function open() {
    if (!offer || busy) return;
    face = undefined;
    opened = offer;
  }

  function close() {
    opened = undefined;
    if (!offer) void tick().then(() => heading?.focus({ preventScroll: true }));
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!opened || stale || !ready || face === undefined || busy) return;
    const { encounterId, revision, participantId, reference, expectedLevel } = opened;
    if (await session.command('advanceSurvivor', { participantId, reference, expectedLevel, hitDieResult: face },
      revision, encounterId)) close();
  }
</script>

{#if advancement}
  <section class="cb-stat-section" aria-labelledby={headingId}>
    <h4 id={headingId} tabindex="-1" bind:this={heading}>Avanzamento del sopravvissuto</h4>
    <p class="shell-hint">Livello {advancement.level} · Dadi Vita {advancement.hitDice.count}d{advancement.hitDice.sides}</p>
    {#if offer}
      <button class="shell-button" type="button" disabled={busy} onclick={open}>Avanza al livello {offer.expectedLevel + 1}</button>
    {/if}
  </section>
{/if}

{#if opened}
  <CompanionDialog title="Avanza il sopravvissuto" busy={session.busy} onclose={close}>
    <CombatCommandStatus {session} onresolved={close} />
    {#if stale && !busy}
      <p class="shell-hint" role="status">L’incontro è cambiato. Riapri l’avanzamento per verificare il profilo.</p>
    {/if}
    <form class="cb-form" onsubmit={submit}>
      <p>{participant.name} · Livello {opened.expectedLevel} → {opened.expectedLevel + 1}</p>
      <label class="shell-field">Risultato del d{opened.sides} fisico
        <input type="number" inputmode="numeric" min="1" max={opened.sides} step="1" bind:value={face}
          required disabled={busy || stale} />
      </label>
      <button class="shell-button shell-primary" type="submit" disabled={!ready || stale || busy}>Registra avanzamento</button>
    </form>
  </CompanionDialog>
{/if}


<style>
  .cb-stat-section { margin-block: 1.1rem; }
  .cb-stat-section p { margin-block: .35rem .65rem; }
</style>
