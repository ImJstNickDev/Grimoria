<script lang="ts">
  import { tick } from 'svelte';
  import { abilityLabels, skillLabels } from '../builder/labels';
  import CompanionDialog from '../game/runtime/CompanionDialog.svelte';
  import CombatCommandStatus from './CombatCommandStatus.svelte';
  import type { CombatParticipant, SurvivorProficiencyKind } from './model';
  import type { CombatSession } from './session.svelte';

  let { participant, session }: { participant: CombatParticipant; session: CombatSession } = $props();

  type Offer = {
    encounterId: string;
    revision: number;
    participantId: string;
    reference: NonNullable<CombatParticipant['reference']>;
    expectedLevel: 2 | 3;
  };
  let opened = $state.raw<(Offer & { level: 2 | 3 })>();
  let choiceId = $state('');
  let values = $state<string[]>([]);
  let heading = $state<HTMLHeadingElement>();
  const headingId = $props.id();
  const recorded = $derived(participant.survivorTalents);
  const encounter = $derived(session.view?.active);
  const busy = $derived(session.busy || session.uncertain);
  const available = $derived(recorded?.options ?? []);
  const selected = $derived(available.find(option => option.id === choiceId));
  const options = $derived(selected?.kind === 'savingThrow' ? Object.entries(abilityLabels)
    : skillLabels.map(([id, , label]) => [id, label]));
  const offer = $derived.by((): Offer | undefined => {
    const reference = participant.reference;
    const level = participant.survivorAdvancement?.level;
    if (!session.view?.sessionId || session.view.mechanicsSuspended
      || !encounter || encounter.phase === 'concluded' || encounter.revision === undefined
      || !encounter.participants.some(member => member.id === participant.id)
      || participant.kind === 'character' || participant.characterId || participant.summonId
      || participant.transformedObject || participant.dead || participant.magicSuppressedSummon?.length
      || !reference?.releaseId || !reference.entryId || !Number.isSafeInteger(reference.revision) || reference.revision < 1
      || !recorded?.openLevels.length || !available.length || (level !== 2 && level !== 3)) return;
    return {
      encounterId: encounter.id, revision: encounter.revision, participantId: participant.id,
      reference: { releaseId: reference.releaseId, entryId: reference.entryId, revision: reference.revision },
      expectedLevel: level,
    };
  });
  const stale = $derived(!!opened && (!offer || offer.encounterId !== opened.encounterId
    || offer.revision !== opened.revision || offer.participantId !== opened.participantId
    || offer.expectedLevel !== opened.expectedLevel || !recorded?.openLevels.includes(opened.level)
    || offer.reference.releaseId !== opened.reference.releaseId || offer.reference.entryId !== opened.reference.entryId
    || offer.reference.revision !== opened.reference.revision));
  const ready = $derived(!!selected && values.length === selected.count
    && values.every(value => options.some(([id]) => id === value))
    && new Set(values).size === values.length);

  function choose(id: string) {
    choiceId = id;
    values = Array.from({ length: available.find(option => option.id === id)?.count ?? 0 }, () => '');
  }

  function label(kind: SurvivorProficiencyKind, count: number, index: number) {
    if (kind === 'savingThrow') return count === 1 ? 'Tiro salvezza' : `Tiro salvezza ${index + 1}`;
    if (count === 1) return 'Abilità';
    if (count === 2) return index === 0 ? 'Prima abilità' : 'Seconda abilità';
    return `Abilità ${index + 1}`;
  }

  function proficiencyName(kind: SurvivorProficiencyKind, id: string) {
    return kind === 'savingThrow' ? abilityLabels[id as keyof typeof abilityLabels] ?? id
      : skillLabels.find(([skill]) => skill === id)?.[2] ?? id;
  }

  function open(level: 2 | 3) {
    if (!offer || busy || !recorded?.openLevels.includes(level)) return;
    choose(available.length === 1 ? available[0].id : '');
    opened = { ...offer, level };
  }

  function close() {
    const level = opened?.level;
    opened = undefined;
    if (!offer || (level && !recorded?.openLevels.includes(level))) {
      void tick().then(() => heading?.focus({ preventScroll: true }));
    }
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!opened || stale || !ready || busy) return;
    const { encounterId, revision, participantId, reference, expectedLevel, level } = opened;
    if (await session.command('chooseSurvivorTalent', { participantId, reference, expectedLevel, level, choiceId, proficiencies: [...values] },
      revision, encounterId)) close();
  }
</script>

{#if recorded && (recorded.choices.length || offer)}
  <section class="cb-stat-section" aria-labelledby={headingId}>
    <h4 id={headingId} tabindex="-1" bind:this={heading}>Talenti del sopravvissuto</h4>
    {#each recorded.choices as saved (saved.level)}
      <p>Livello {saved.level} · {saved.label} · {saved.proficiencies.map(id => proficiencyName(saved.kind, id)).join(', ')}</p>
    {/each}
    {#if offer}
      {#each recorded.openLevels as level (level)}
        <button class="shell-button" type="button" disabled={busy} onclick={() => open(level)}>Scegli talento di livello {level}</button>
      {/each}
    {/if}
  </section>
{/if}

{#if opened}
  <CompanionDialog title="Scegli il talento del sopravvissuto" busy={session.busy} onclose={close}>
    <CombatCommandStatus {session} onresolved={close} />
    {#if stale && !busy}
      <p class="shell-hint" role="status">L’incontro è cambiato. Riapri la scelta per verificare il profilo.</p>
    {/if}
    <form class="cb-form" onsubmit={submit}>
      <p>{participant.name} · Livello {opened.level}</p>
      <label class="shell-field">Talento
        <select value={choiceId} onchange={event => choose(event.currentTarget.value)} required disabled={busy || stale}>
          <option value="">Seleziona un talento</option>
          {#each available as option (option.id)}
            <option value={option.id}>{option.label}</option>
          {/each}
        </select>
      </label>
      {#if selected}
        {#each values as _, index (index)}
          <label class="shell-field">{label(selected.kind, selected.count, index)}
            <select bind:value={values[index]} required disabled={busy || stale}>
              <option value="">Seleziona una competenza</option>
              {#each options as [key, name] (key)}
                <option value={key} disabled={values.some((value, other) => value === key && other !== index)}>{name}</option>
              {/each}
            </select>
          </label>
        {/each}
      {/if}
      <button class="shell-button shell-primary" type="submit" disabled={!ready || stale || busy}>Registra talento</button>
    </form>
  </CompanionDialog>
{/if}

<style>
  .cb-stat-section { margin-block: 1.1rem; }
  .cb-stat-section p { margin-block: .35rem .65rem; }
</style>
