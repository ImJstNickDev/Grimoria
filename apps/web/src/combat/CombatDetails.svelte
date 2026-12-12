<script lang="ts">
  import { readEntry, authorizedIllustrationUrl, type CatalogDetail, type CatalogLink } from '../catalog/api';
  import { abilityLabels } from '../builder/labels';
  import { renderBackstory } from '../builder/profile-markdown';
  import CompanionDialog from '../game/runtime/CompanionDialog.svelte';
  import { combatError } from './api';
  import EntryIllustration from '../catalog/EntryIllustration.svelte';
  import EntryFacts from '../catalog/EntryFacts.svelte';
  import { readInventory, type Item } from '../game/inventory/api';
  import { readRuntime, type RuntimeView } from '../game/runtime-api';
  import { damageTypes, type DamageType } from '../game/hp-model';
  import { signed } from '../game/runtime/model';
  import { movementLabels, movementText } from './presentation';
  import { creatureKinds, type CombatParticipant } from './model';
  import {
    communicationForm, creatureCommunication, currentCombatDetail, isCommunicationNote, remainingCombatCatalogFacts,
    type CombatCatalogDetail,
  } from './communication';
  import type { CombatSession } from './session.svelte';
  import CombatHealth from './CombatHealth.svelte';
  import CombatPools from './CombatPools.svelte';
  import CombatEffects from './CombatEffects.svelte';
  import CreatureActions from './CreatureActions.svelte';
  import CreatureAntimagic from './CreatureAntimagic.svelte';
  import CreatureSphere, { type SphereChoice } from './CreatureSphere.svelte';
  import CreatureWebs from './CreatureWebs.svelte';
  import CreatureRetaliations from './CreatureRetaliations.svelte';
  import CreatureHitReactions from './CreatureHitReactions.svelte';
  import CreatureGrapples from './CreatureGrapples.svelte';
  import ClassicGrapple from './ClassicGrapple.svelte';
  import CombatHelp from './CombatHelp.svelte';
  import ItemAttackReplacement from './ItemAttackReplacement.svelte';
  import ItemCleansing from './ItemCleansing.svelte';
  import SummonLifecycle from './SummonLifecycle.svelte';
  import CreatureConcentration from './CreatureConcentration.svelte';
  import CreatureFormExit from './CreatureFormExit.svelte';
  import CreatureSidekick from './CreatureSidekick.svelte';
  import SurvivorAdvancement from './SurvivorAdvancement.svelte';
  import SurvivorTalents from './SurvivorTalents.svelte';

  let { campaignId, participant, participants, session, revision }: {
    campaignId: string; participant: CombatParticipant; participants: CombatParticipant[]; session: CombatSession; revision: number;
  } = $props();

  type StatText = { name: string; description?: string; entry?: { target: string }; damage?: unknown };
  const sections = {
    traits:'Tratti', actions:'Azioni', bonusActions:'Azioni bonus', reactions:'Reazioni',
    legendaryActions:'Azioni leggendarie', mythicActions:'Azioni mitiche', lairActions:'Azioni di tana',
    spellcasting:'Incantesimi', regionalEffects:'Effetti regionali', notes:'Note',
  } as const;

  const sizes: Record<string, string> = {
    tiny: 'Minuscola', small: 'Piccola', medium: 'Media', large: 'Grande', huge: 'Enorme', gargantuan: 'Mastodontica',
  };
  const proficiencies = $derived.by(() => ({
    saves: values(stats?.saves, 'ability'), skills: values(stats?.skills, 'name'),
  }));
  let runtime = $state.raw<RuntimeView>();
  let weapons = $state.raw<Item[]>([]);
  let loadedDetail = $state.raw<CombatCatalogDetail>();
  let loadedCommunicationForm = $state.raw<CombatCatalogDetail>();
  let selectedAbility = $state.raw<CatalogLink>();
  let abilityDetail = $state.raw<CatalogDetail>();
  let abilityError = $state('');
  let sphereChoice = $state<SphereChoice>();
  let sphereRevision = $state<number>();
  const sphereEnds = $derived(session.view?.active?.creatureSphereEnds?.filter(row => row.targetId === participant.id) ?? []);
  function openSphere(choice: SphereChoice) {
    sphereRevision = revision;
    sphereChoice = choice;
  }
  const characterId = $derived(participant.characterId);
  const detailScope = $derived({ campaignId, participantId: participant.id, catalogRevision: revision });
  const detail = $derived(currentCombatDetail(loadedDetail, detailScope, participant.reference));
  const stats = $derived(participant.statBlock ?? detail?.data.statBlock as Record<string, unknown> | undefined);
  const communicationReference = $derived(communicationForm(participant.transformation));
  const communicationDetail = $derived(communicationReference
    ? currentCombatDetail(loadedCommunicationForm, detailScope, communicationReference) : detail);
  const communication = $derived(creatureCommunication(
    communicationDetail, participant.statBlock, participant.transformation?.blocksSpeech,
  ));
  const abilityScores = $derived(stats?.abilities as Record<keyof typeof abilityLabels, number> | undefined);
  const movement = $derived(participant.creatureMovement);
  const printedSpeeds = $derived(Array.isArray(stats?.movement) ? stats.movement.flatMap(rate =>
    rate && typeof rate.mode === 'string' && typeof rate.feet === 'number'
      ? [`${movementLabels[rate.mode as keyof typeof movementLabels] ?? rate.mode} ${movementText(rate.feet)}`] : []) : []);
  const subtype = $derived([stats?.type, typeof stats?.size === 'string' ? sizes[stats.size] : undefined].filter(Boolean).join(' · '));

  $effect(() => {
    const character = characterId;
    void revision;
    if (!character) return;
    const controller = new AbortController();
    void readRuntime(campaignId, character, controller.signal).then(result => {
      if (!controller.signal.aborted) runtime = result;
    }).catch(() => { if (!controller.signal.aborted) runtime = undefined; });
    void readInventory(campaignId, character, controller.signal).then(result => {
      if (!controller.signal.aborted) weapons = result.items.filter(item => item.gear?.weapon && item.gear.equipped);
    }).catch(() => { if (!controller.signal.aborted) weapons = []; });
    return () => controller.abort();
  });

  $effect(() => {
    const scope = detailScope;
    const reference = participant.reference;
    if (!reference) return;
    const controller = new AbortController();
    void readEntry(scope.campaignId, { ...reference, includeLinks: true }, undefined, controller.signal).then(result => {
      if (!controller.signal.aborted) loadedDetail = { ...scope, detail: result };
    }).catch(() => { if (!controller.signal.aborted) loadedDetail = undefined; });
    return () => controller.abort();
  });

  $effect(() => {
    const scope = detailScope;
    const reference = communicationReference;
    if (!reference) return;
    const controller = new AbortController();
    void readEntry(scope.campaignId, { ...reference, includeLinks: true }, undefined, controller.signal).then(result => {
      if (!controller.signal.aborted) loadedCommunicationForm = { ...scope, detail: result };
    }).catch(() => { if (!controller.signal.aborted) loadedCommunicationForm = undefined; });
    return () => controller.abort();
  });

  $effect(() => {
    const link = selectedAbility;
    abilityDetail = undefined;
    abilityError = '';
    if (!link) return;
    const controller = new AbortController();
    const target = { entryId: link.target, releaseId: link.releaseId, revision: link.revision };
    void readEntry(campaignId, target, undefined, controller.signal).then(result => {
      if (!controller.signal.aborted) abilityDetail = result;
    }).catch(error => {
      if (!controller.signal.aborted) abilityError = combatError(error, 'Descrizione della capacità non disponibile.');
    });
    return () => controller.abort();
  });

  function values(entries: unknown, key: 'name' | 'ability') {
    if (!Array.isArray(entries)) return '';
    return entries.flatMap(row => {
      if (!row || typeof row[key] !== 'string' || typeof row.bonus !== 'number') return [];
      const label = key === 'ability' ? abilityLabels[row[key] as keyof typeof abilityLabels] ?? row[key] : row[key];
      return [label + ' ' + signed(row.bonus)];
    }).join(' · ');
  }
  function sectionText(key: keyof typeof sections): StatText[] {
    const entries = stats?.[key];
    if (!Array.isArray(entries)) return [];
    return key === 'notes'
      ? entries.filter(entry => !isCommunicationNote(entry)) : entries;
  }
</script>

<header class="cb-stat-heading">
  <h3>{participant.name}</h3>
  <p class="shell-hint">{participant.transformedObject ? 'Oggetto trasformato' : participant.kind === 'character' ? 'Personaggio' : creatureKinds[participant.kind]}
    {subtype ? ' · ' + subtype : ''}{detail?.sourceName ? ' · ' + detail.sourceName : ''}
  </p>
</header>
<CombatHealth {campaignId} {participant} {session} {revision} />
<SurvivorAdvancement {participant} {session} />
<SurvivorTalents {participant} {session} />
{#if participant.antimagicCone}<CreatureAntimagic {participant} {participants} {session} />{/if}
{#if session.view?.active}
  {#key participant.id}
    <CreatureHitReactions participantId={participant.id} {participants} {session} />
    <CreatureRetaliations {participant} {participants} {session} />
  {/key}
{/if}
{#if participant.webs?.length}<CreatureWebs {participant} {session} isDm />{/if}
<!-- Each command is scoped to the participant selected in the encounter. -->
{#if participant.grapples?.some(link => !link.contest)}
  {#key participant.id}<CreatureGrapples {participant} {session} />{/key}
{/if}
{#if participant.classicGrapple && session.view?.active?.classicGrappleSources}
  {#key participant.id}<ClassicGrapple {participant} {participants} {session} />{/key}
{/if}
{#if session.view?.active}
  {#key participant.id}<CombatHelp {campaignId} encounter={session.view.active} {participant} {session} />{/key}
{/if}
{#if participant.characterId && session.view?.active}
  {#key participant.id}<ItemAttackReplacement encounter={session.view.active} {participant} {session} />{/key}
  {#key participant.id}<ItemCleansing encounter={session.view.active} {participant} {session} />{/key}
{/if}
{#if participant.creatureActions && session.view?.active}
  {#key participant.id}
    <CreatureActions participantId={participant.id} actions={participant.creatureActions} temporaryHp={participant.temporaryHp} {session} />
  {/key}
{/if}
{#if participant.creatureSphere || sphereEnds.length}
  <section class="cb-stat-section" aria-label="Sfera infuocata">
    <h4>Sfera infuocata</h4>
    {#if participant.creatureSphere}
      {@const sphere = participant.creatureSphere}
      <p class="shell-hint">Posizione · {sphere.position}</p>
      {#if sphere.canMove}
        <button type="button" class="shell-button" disabled={session.busy || session.uncertain}
          onclick={() => openSphere({ kind: 'move', sphere })}>Muovi la sfera</button>
      {/if}
    {/if}
    {#each sphereEnds as opportunity (opportunity.id)}
      <button type="button" class="shell-button" disabled={session.busy || session.uncertain}
        onclick={() => openSphere({ kind: 'end', opportunity })}>Fine turno · {opportunity.source}</button>
    {/each}
  </section>
{/if}
{#if sphereChoice}
  <CreatureSphere choice={sphereChoice} participantId={participant.id} revision={sphereRevision}
    {session} onclose={() => sphereChoice = undefined} />
{/if}
{#if participant.summonId}
  {#if participant.summonPlacement}<p class="shell-hint">Posizione iniziale · {participant.summonPlacement}</p>{/if}
  {#if participant.sharesControllerLanguages}<p class="shell-hint">Comprende le lingue di chi l’ha evocata.</p>{/if}
  <SummonLifecycle {participant} {participants} {session} isDm />
{/if}
{#if participant.kind !== 'character' && !session.view?.mechanicsSuspended}
  {#key participant.id}
    <CreatureConcentration {campaignId} {participant} {participants} {session} isDm />
    <CreatureSidekick {campaignId} {participant} {session} />
    <CreatureFormExit {participant} {session} isDm />
  {/key}
{/if}
{#if participant.notes}<p class="reading-prose cb-stat-notes">{participant.notes}</p>{/if}
{#if abilityScores}
  <section class="cb-abilities" aria-label="Caratteristiche">
    {#each Object.entries(abilityLabels) as [key, label] (key)}
      {@const score = abilityScores[key as keyof typeof abilityLabels]}
      {#if score !== undefined}<div><small>{label}</small><strong>{score}</strong><span>{signed(Math.floor((score - 10) / 2))}</span></div>{/if}
    {/each}
  </section>
{/if}
{#if movement?.speeds.length || movement?.notes.length || movement?.unresolvedModes?.length || !movement && printedSpeeds.length || proficiencies.saves || proficiencies.skills || Array.isArray(stats?.senses)}
  <dl class="cb-stat-facts">
    {#if movement?.speeds.length}
      <div><dt>Velocità</dt><dd>{movement.speeds.map(rate =>
        `${movementLabels[rate.mode]} ${movementText(rate.feet)}${rate.baseFeet !== rate.feet
          ? ` (base ${movementText(rate.baseFeet)})` : ''}`).join(' · ')}</dd></div>
    {:else if !movement && printedSpeeds.length}
      <div><dt>Velocità</dt><dd>{printedSpeeds.join(' · ')}</dd></div>
    {/if}
    {#if movement?.hover}<div><dt>Volo stazionario</dt><dd>Può restare in aria anche con velocità zero.</dd></div>{/if}
    {#if movement?.notes.length}<div><dt>Movimento al tavolo</dt><dd>{movement.notes.join(' · ')}</dd></div>{/if}
    {#if movement?.unresolvedModes?.length}
      <div><dt>Velocità da verificare al tavolo</dt><dd>{movement.unresolvedModes.map(mode => movementLabels[mode]).join(' · ')}</dd></div>
    {/if}
    {#if proficiencies.saves}<div><dt>Tiri salvezza</dt><dd>{proficiencies.saves}</dd></div>{/if}
    {#if proficiencies.skills}<div><dt>Abilità</dt><dd>{proficiencies.skills}</dd></div>{/if}
    {#if Array.isArray(stats?.senses) && stats.senses.length}<div><dt>Sensi</dt><dd>{stats.senses.join(' · ')}</dd></div>{/if}
  </dl>
{/if}
{#if communication.spoken.length || communication.notes.length}
  <section class="cb-stat-section" aria-label="Comunicazione">
    <h4>Comunicazione</h4>
    <dl class="cb-stat-prose">
      {#if communication.spoken.length}
        <div><dt>Lingue parlate</dt><dd>{communication.spoken.join(' · ')}</dd></div>
      {/if}
      {#if communication.notes.length}
        <div><dt>Altre modalità di comunicazione al tavolo</dt>
          {#each communication.notes as note}
            <dd class="reading-prose">{@html renderBackstory(note)}</dd>
          {/each}
        </div>
      {/if}
    </dl>
  </section>
{/if}
{#if participant.hpRules?.defenses?.length}
  <section class="cb-stat-section">
    <h4>Difese</h4>
    <ul class="cb-list">
      {#each participant.hpRules.defenses as defense}
        <li class="cb-defense"><strong>{{immunity:'Immunità', resistance:'Resistenza', vulnerability:'Vulnerabilità'}[defense.kind]}</strong>
          {defense.type === 'all' ? 'Tutti i danni tipizzati' : damageTypes[defense.type]}{defense.applicability === 'table' ? ' · Verifica al tavolo' : ''}
        </li>
      {/each}
    </ul>
  </section>
{/if}
{#if stats}
  {#each Object.entries(sections) as [section, title] (section)}
    {@const entries = sectionText(section as keyof typeof sections)}
    {#if entries.length}
      <section class="cb-stat-section" aria-label={title}>
        <h4>{title}</h4>
        <dl class="cb-stat-prose">
          {#each entries as entry}
            {@const linkedAbility = entry.entry?.target ? detail?.links?.find(link => link.target === entry.entry?.target) : undefined}
            <div><dt>{entry.name}</dt>
              {#if entry.description}<dd class="reading-prose">{@html renderBackstory(entry.description)}</dd>{/if}
              {#if linkedAbility}
                <dd><button class="shell-button shell-plain" type="button" onclick={() => selectedAbility = linkedAbility}>Leggi {linkedAbility.name}</button></dd>
              {/if}
            </div>
          {/each}
        </dl>
      </section>
    {/if}
  {/each}
{/if}
{#if detail}
  <details class="cb-compendium">
    <summary>Voce del Compendium · {detail.name}</summary>
    {#each detail.illustrations ?? [] as illustration, index (illustration.url)}
      <EntryIllustration {illustration} src={authorizedIllustrationUrl(campaignId, detail, index, illustration.url)} onUnavailable={() => {}} />
    {/each}
    {#if detail.description}<div class="reading-prose">{@html renderBackstory(detail.description)}</div>{/if}
    <EntryFacts data={remainingCombatCatalogFacts(detail.data)} language={detail.language} price={detail.price} />
  </details>
{/if}
{#if weapons.length || runtime?.resources.length}
  <details class="cb-compendium">
    <summary>Armi e risorse della scheda</summary>
    {#if weapons.length}
      <ul class="cb-list" aria-label="Armi equipaggiate">
        {#each weapons as item (item.id)}
          {@const weapon = item.gear?.weapon}
          {#if weapon}
            <li class="cb-defense">
              <strong>{item.name}</strong>
              {weapon.attackBonus != null ? signed(weapon.attackBonus) + ' a colpire · ' : ''}
              {weapon.damage.map(damage => damage.formula + ' ' + (damageTypes[damage.damageType as DamageType] ?? damage.damageType)).join(', ')}
              {weapon.mastery ? ' · ' + weapon.mastery.name : ''}
              <small>{weapon.properties.map(property => property.name).join(' · ')}</small>
            </li>
          {/if}
        {/each}
      </ul>
    {/if}
    {#if runtime?.resources.length}
      <ul class="cb-list" aria-label="Risorse">
        {#each runtime.resources as resource (resource.id)}<li class="cb-defense">{resource.name} · {resource.current} / {resource.maximum}</li>{/each}
      </ul>
    {/if}
  </details>
{/if}
{#if session.view?.active?.phase === 'running' && participant.economy}
  <section class="cb-stat-section" aria-label="Disponibilità del turno">
    <h4>Disponibilità del turno</h4>
    <CombatPools {participant} {session} isDm />
  </section>
{/if}
<CombatEffects {campaignId} {participant} {participants} {session} catalogLinks={detail?.links} />

{#if selectedAbility}
  <CompanionDialog title={selectedAbility.name} onclose={() => selectedAbility = undefined}>
    {#if abilityError}<p class="shell-alert" role="alert">{abilityError}</p>
    {:else if abilityDetail}
      <p class="shell-hint">{abilityDetail.sourceName}</p>
      <div class="reading-prose">{@html renderBackstory(abilityDetail.description)}</div>
      <EntryFacts data={abilityDetail.data} language={abilityDetail.language} />
    {:else}<p class="shell-hint" role="status">Lettura della capacità…</p>{/if}
  </CompanionDialog>
{/if}

<style>
  .cb-stat-heading { margin-block-end: .8rem; }
  .cb-stat-heading h3 { margin: 0 0 .25rem; font: clamp(1.6rem, 3vw, 2.45rem)/1.13 var(--heading); overflow-wrap: anywhere; }
  .cb-stat-heading p { margin: 0; }
  .cb-stat-notes { white-space: pre-wrap; }
  .cb-abilities { display: grid; grid-template-columns: repeat(auto-fit,minmax(min(100%, 4.65rem), 1fr)); gap: .35rem; padding-block: .75rem; }
  .cb-abilities > div { display: grid; text-align: center; padding: .38rem .15rem; background: var(--raised); border-radius: var(--radius-control); }
  .cb-abilities strong { font-size: 1.2rem; }
  .cb-abilities :is(small,span) { color: var(--muted); font-size: .73rem; overflow-wrap: anywhere; }
  .cb-stat-facts > div { margin-block: .3rem; }
  .cb-stat-facts dt { font-weight: 600; }
  .cb-stat-facts dd { margin: .15rem 0 0; font-size: .88rem; color: var(--muted); }
  .cb-stat-section { margin-block: 1.1rem; }
  .cb-stat-prose div { margin-block: .7rem; }
  .cb-stat-prose dt { font-weight: 700; }
  .cb-stat-prose dd { margin: .2rem 0 .45rem; }
  .cb-stat-prose dd :global(p) { margin: .2rem 0 .5rem; }
  .cb-defense { padding: .5rem 0; }
  .cb-defense small { display: block; color: var(--muted); }
  .cb-compendium { margin-block: .85rem; }
</style>
