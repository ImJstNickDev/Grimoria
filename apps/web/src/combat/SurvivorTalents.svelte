<script lang="ts">
  import { tick } from 'svelte';
  import { abilityLabels, skillLabels } from '../builder/labels';
  import CompanionDialog from '../game/runtime/CompanionDialog.svelte';
  import CombatCommandStatus from './CombatCommandStatus.svelte';
  import type { CombatParticipant, SurvivorTalentChoice } from './model';
  import type { CombatSession } from './session.svelte';

  let { participant, session }: { participant: CombatParticipant; session: CombatSession } = $props();

  type Talent = SurvivorTalentChoice['talent'];
  type Ability = keyof typeof abilityLabels;
  type Offer = {
    encounterId: string;
    revision: number;
    participantId: string;
    reference: NonNullable<CombatParticipant['reference']>;
    expectedLevel: 2 | 3;
  };
  const names: Record<Talent, string> = { resilience: 'Resilienza', skillful: 'Abile' };
  const talents: Talent[] = ['resilience', 'skillful'];
  let opened = $state.raw<(Offer & { level: 2 | 3 })>();
  let talent = $state<Talent>();
  let ability = $state<Ability>();
  let first = $state('');
  let second = $state('');
  let heading = $state<HTMLHeadingElement>();
  const headingId = $props.id();
  const recorded = $derived(participant.survivorTalents);
  const encounter = $derived(session.view?.active);
  const busy = $derived(session.busy || session.uncertain);
  const available = $derived(talents.filter(name => !recorded?.choices.some(row => row.choice.talent === name)));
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
  const choice = $derived.by((): SurvivorTalentChoice | undefined => {
    if (!talent || !available.includes(talent)) return;
    if (talent === 'resilience' && ability) return { talent, ability };
    if (talent === 'skillful' && first && second && first !== second) return { talent, skills: [first, second] };
  });

  function open(level: 2 | 3) {
    if (!offer || busy || !recorded?.openLevels.includes(level)) return;
    talent = available.length === 1 ? available[0] : undefined;
    ability = undefined;
    first = '';
    second = '';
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
    if (!opened || stale || !choice || busy) return;
    const { encounterId, revision, participantId, reference, expectedLevel, level } = opened;
    if (await session.command('chooseSurvivorTalent', { participantId, reference, expectedLevel, level, choice },
      revision, encounterId)) close();
  }
</script>

{#if recorded && (recorded.choices.length || offer)}
  <section class="cb-stat-section" aria-labelledby={headingId}>
    <h4 id={headingId} tabindex="-1" bind:this={heading}>Talenti del sopravvissuto</h4>
    {#each recorded.choices as { level, choice: saved } (level)}
      <p>Livello {level} · {names[saved.talent]} · {saved.talent === 'resilience' ? abilityLabels[saved.ability]
        : saved.skills.map(skill => skillLabels.find(([id]) => id === skill)?.[2] ?? skill).join(', ')}</p>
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
        <select bind:value={talent} required disabled={busy || stale}>
          <option value={undefined}>Seleziona un talento</option>
          {#each available as name (name)}
            <option value={name}>{names[name]}</option>
          {/each}
        </select>
      </label>
      {#if talent === 'resilience'}
        <label class="shell-field">Tiro salvezza
          <select bind:value={ability} required disabled={busy || stale}>
            <option value={undefined}>Seleziona una caratteristica</option>
            {#each Object.entries(abilityLabels) as [key, name] (key)}
              <option value={key}>{name}</option>
            {/each}
          </select>
        </label>
      {:else if talent === 'skillful'}
        <label class="shell-field">Prima abilità
          <select bind:value={first} required disabled={busy || stale}>
            <option value="">Seleziona un’abilità</option>
            {#each skillLabels as [key, , name] (key)}
              <option value={key} disabled={key === second}>{name}</option>
            {/each}
          </select>
        </label>
        <label class="shell-field">Seconda abilità
          <select bind:value={second} required disabled={busy || stale}>
            <option value="">Seleziona un’abilità</option>
            {#each skillLabels as [key, , name] (key)}
              <option value={key} disabled={key === first}>{name}</option>
            {/each}
          </select>
        </label>
      {/if}
      <button class="shell-button shell-primary" type="submit" disabled={!choice || stale || busy}>Registra talento</button>
    </form>
  </CompanionDialog>
{/if}

<style>
  .cb-stat-section { margin-block: 1.1rem; }
  .cb-stat-section p { margin-block: .35rem .65rem; }
</style>
