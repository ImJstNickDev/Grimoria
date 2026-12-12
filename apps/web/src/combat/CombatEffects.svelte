<script lang="ts">
  import { tick } from 'svelte';
  import type { CatalogLink } from '../catalog/api';
  import { advantages } from '../narrative/rolls';
  import { abilityLabels } from '../builder/labels';
  import { describeEffectModifier } from '../game/runtime/effect-model';
  import EffectEditor from '../game/runtime/EffectEditor.svelte';
  import CompanionDialog from '../game/runtime/CompanionDialog.svelte';
  import SuppressionEditor from '../game/runtime/SuppressionEditor.svelte';
  import type { EffectInput, RuntimeEffect, SetSuppression } from '../game/effects-api';
  import Icon from '../ui/Icon.svelte';
  import CombatCommandStatus from './CombatCommandStatus.svelte';
  import type { CombatEffect, CombatParticipant, CreatureEffectSave, EffectDuration } from './model';
  import type { CombatSession } from './session.svelte';

  type DefensePredicate = {kind: 'whileEffectActive'; effect: {target: string}}
    | {kind: 'exceptRoleSource'; role: string; distinctFromTarget?: true};

  let { campaignId, participant, participants, session, catalogLinks = [] }: {
    campaignId: string; participant: CombatParticipant; participants: CombatParticipant[]; session: CombatSession;
    catalogLinks?: CatalogLink[];
  } = $props();

  const conditionNames: Record<string, string> = {
    grappled:'Afferrato', restrained:'Trattenuto', incapacitated:'Incapacitato', paralyzed:'Paralizzato',
    petrified:'Pietrificato', stunned:'Stordito', unconscious:'Privo di sensi', prone:'Prono',
    blinded:'Accecato', charmed:'Affascinato', deafened:'Assordato', frightened:'Spaventato', invisible:'Invisibile', poisoned:'Avvelenato',
  };
  const anchorNames = {
    activatorReturn: 'Ritorno del turno dell’attivatore',
    turnStart: 'Inizio del turno indicato',
    turnEnd: 'Fine del turno indicato',
  };
  let editing = $state<'apply' | 'correct' | 'anchorEffect' | 'resumeEffect' | 'endEffect' | 'resolveCreatureEffectSave' | 'magicSuppression' | 'magicPresence'>();
  let opportunity = $state<CreatureEffectSave>();
  let saveDc = $state<number | undefined>();
  let saveTotal = $state<number | undefined>();
  let effect = $state<CombatEffect>();
  let condition = $state('');
  let defenseChoice = $state('');
  let effectState = $state<'' | 'active' | 'inactive'>('');
  let roleParticipantId = $state('');
  let effectSourceId = $state('');
  let defenseReason = $state('');
  let rounds = $state<number | undefined>(1);
  let anchor = $state<EffectDuration['anchor']>('activatorReturn');
  let anchorParticipantId = $state('');
  let openedRevision = $state<number>();
  let openedSheetRevision = $state<number>();
  let heading = $state<HTMLHeadingElement>();
  const initial = $derived(effect ? ({
    ...effect,
    source: effect.source ?? null,
    reference: effect.reference ?? null,
    declaredModifiers: effect.declaredModifiers ?? [],
    qualified: false,
    qualifiedContributionSuppressed: false,
  } satisfies RuntimeEffect) : undefined);
  const title = $derived(editing === 'apply' ? 'Applica una condizione o un effetto'
    : editing === 'correct' ? 'Correggi effetto' : editing === 'anchorEffect' ? 'Durata nei turni'
      : editing === 'resumeEffect' ? 'Riprendi conteggio'
      : editing === 'resolveCreatureEffectSave' ? 'Tiro salvezza di fine turno'
      : editing === 'magicSuppression' || editing === 'magicPresence' ? 'Soppressione magica' : 'Termina effetto');
  const suppressors = $derived(session.view?.active?.suppressionSources ?? []);
  const summonSuppressors = $derived(suppressors.filter(source => source.suppressesSummons));
  const conditionDefenses = $derived.by(() => {
    const stored = participant.statBlock;
    const block = (stored?.statBlock ?? stored) as typeof stored;
    const defenses = block?.defenses as {immunities?: {target: string; predicate?: DefensePredicate}[]} | undefined;
    if (!condition || participant.characterId || !Array.isArray(defenses?.immunities)) return [];
    return defenses.immunities.filter(entry => typeof entry?.target === 'string'
      && entry.target.startsWith('condition.') && entry.target.endsWith(`.condition-${condition}`));
  });
  const defenseOptions = $derived.by(() => {
    const options = new Map<string, {predicate: DefensePredicate; label: string}>();
    for (const {predicate} of conditionDefenses) {
      if (predicate?.kind === 'whileEffectActive') {
        const target = predicate.effect.target;
        const name = catalogLinks.find(link => link.target === target)?.name ?? target;
        options.set(`effect:${target}`, {predicate, label: `Stato di ${name}`});
      } else if (predicate?.kind === 'exceptRoleSource') {
        options.set(`role:${predicate.role}`, {predicate, label: `Origine · ${predicate.role.replaceAll('-', ' ')}`});
      }
    }
    return Array.from(options);
  });
  const defense = $derived(defenseOptions.find(([key]) => key === defenseChoice)?.[1].predicate);
  const roleCandidates = $derived(defense?.kind === 'exceptRoleSource' && defense.distinctFromTarget
    ? participants.filter(entry => entry.id !== participant.id) : participants);
  const overrideImmunity = $derived(defenseChoice === 'override' && conditionDefenses.length > 0);
  const defenseAttestation = $derived.by(() => {
    if (defense?.kind === 'whileEffectActive' && effectState) {
      return {kind: 'effectState', effectTarget: defense.effect.target, active: effectState === 'active'};
    }
    if (defense?.kind === 'exceptRoleSource'
      && roleCandidates.some(entry => entry.id === roleParticipantId)
      && participants.some(entry => entry.id === effectSourceId)) {
      return {kind: 'roleSource', role: defense.role, roleParticipantId, effectSourceId};
    }
  });
  const canApply = $derived(!defenseChoice || ((!!defenseAttestation || overrideImmunity) && !!defenseReason.trim()));

  function resetDefenseEvidence() {
    effectState = '';
    roleParticipantId = '';
    effectSourceId = '';
    defenseReason = '';
  }
  function resetDefense() {
    defenseChoice = '';
    resetDefenseEvidence();
  }

  async function openSave(entry: CombatEffect, next: CreatureEffectSave) {
    opportunity = next;
    saveDc = undefined;
    saveTotal = undefined;
    await open('resolveCreatureEffectSave', entry);
  }

  async function open(next: typeof editing, selected?: CombatEffect) {
    effect = selected;
    editing = next;
    condition = selected?.condition ?? '';
    resetDefense();
    rounds = selected?.duration?.roundsRemaining ?? 1;
    anchor = selected?.duration?.anchor ?? 'activatorReturn';
    const currentAnchor = selected?.duration?.anchorParticipantId;
    anchorParticipantId = currentAnchor && participants.some(entry => entry.id === currentAnchor) ? currentAnchor : selected?.duration ? '' : participant.id;
    captureRevision();
    await tick();
    heading?.focus({ preventScroll: true });
  }
  function captureRevision() {
    openedRevision = session.view?.active?.revision;
    openedSheetRevision = participant.sheetRevision;
    if (editing === 'resolveCreatureEffectSave' && opportunity) {
      const current = participant.effectSaves?.find(window => window.id === opportunity?.id);
      if (current) {
        const previous = opportunity.physicalSaveOffer;
        const next = current.physicalSaveOffer;
        if (previous?.physicalDice?.token !== next?.physicalDice?.token
          || previous?.mode !== next?.mode || previous?.automaticFailure !== next?.automaticFailure) saveTotal = undefined;
        opportunity = current;
      }
    }
  }
  const stale = $derived(openedRevision !== session.view?.active?.revision || openedSheetRevision !== participant.sheetRevision);
  const unavailable = $derived(editing === 'resolveCreatureEffectSave'
    && !participant.effectSaves?.some(window => window.id === opportunity?.id));
  function close() { editing = undefined; }
  async function apply(input: EffectInput) {
    if (!canApply || stale || session.busy || session.uncertain) return;
    const operation = editing === 'correct' ? 'correct' : 'apply';
    if (await session.command('condition', {
      participantId: participant.id, effectId: effect?.id, operation, expectedSheetRevision: openedSheetRevision,
      effect: { ...input, ...(condition ? { condition } : {}) },
      ...(defenseAttestation ? {defenseAttestation, reason: defenseReason.trim()} : {}),
      ...(overrideImmunity ? {overrideImmunity, reason: defenseReason.trim()} : {}),
    }, openedRevision)) close();
  }
  async function setSuppression(operation: SetSuppression) {
    if (await session.command('magicSuppression', {
      participantId: participant.id, sourceId: operation.sourceId, target: operation.target, enabled: operation.enabled,
    }, openedRevision)) close();
  }
  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!editing || !effect || stale) return;
    if (editing === 'resolveCreatureEffectSave') {
      if (!opportunity || unavailable) return;
      const automatic = opportunity.physicalSaveOffer?.automaticFailure;
      if (!automatic && (saveDc === undefined || saveTotal === undefined)) return;
      if (await session.command(editing, {
        participantId: participant.id, opportunityId: opportunity.id,
        dc: automatic ? undefined : saveDc, total: automatic ? undefined : saveTotal,
        expectedPhysicalDice: opportunity.physicalSaveOffer?.physicalDice?.token,
        expectedMode: opportunity.physicalSaveOffer?.mode,
      }, openedRevision)) close();
      return;
    }
    if (await session.command(editing, {
      participantId: participant.id, effectId: effect.id, expectedSheetRevision: openedSheetRevision,
      ...(editing === 'anchorEffect' ? { rounds, anchor, anchorParticipantId } : {}),
      ...(editing === 'resumeEffect' ? { anchorParticipantId } : {}),
    }, openedRevision)) close();
  }
</script>

<section class="cb-effects" aria-label="Condizioni ed effetti">
  <div class="cb-section-heading">
    <h4>Condizioni ed effetti</h4>
    <button class="shell-button shell-plain" type="button" disabled={session.busy || session.uncertain} onclick={() => open('apply')}>
      <Icon name="plus" size={16} /> Applica
    </button>
  </div>
  {#if participant.summonId && !participant.transformedObject && summonSuppressors.length}
    <button class="shell-button" type="button" disabled={session.busy || session.uncertain} onclick={() => open('magicSuppression')}>
      {participant.magicSuppressedSummon?.length ? 'Evocazione temporaneamente assente' : 'Attesta posizione dell’evocazione'}
    </button>
  {/if}
  {#if !participant.characterId && suppressors.length}
    <button class="shell-button" type="button" disabled={session.busy || session.uncertain} onclick={() => open('magicPresence')}>
      {participant.antimagicZones?.length ? 'Posizione in antimagia attestata' : 'Attesta posizione in antimagia'}
    </button>
  {/if}
  {#if participant.effects?.length}
    <ul class="cb-list">
      {#each participant.effects as entry (entry.id)}
        {@const savingThrow = participant.effectSaves?.find(window => window.effectId === entry.id)}
        <li>
          <div class="cb-effect-top">
            <div>
              <strong>{entry.name}</strong>
              {#if entry.condition && conditionNames[entry.condition] !== entry.name}<small>{conditionNames[entry.condition] ?? entry.condition}</small>{/if}
              {#if entry.source}<small>{entry.source}</small>{/if}
            </div>
            {#if entry.duration?.status === 'counting'}
              <small class:expiring={entry.duration.roundsRemaining === 1}>
                {entry.duration.roundsRemaining === 1 ? 'Ultimo round' : entry.duration.roundsRemaining + ' round residui'}
              </small>
            {:else if entry.duration?.status === 'suspended'}
              <small>Conteggio sospeso · {entry.duration.roundsRemaining} round</small>
            {:else}<small>Attivo</small>{/if}
          </div>
          <details>
            <summary>Dettagli e durata di {entry.name}</summary>
            {#if entry.description}<p class="reading-prose">{entry.description}</p>{/if}
            {#if entry.magicallySuppressed}<p class="shell-hint">Contributi sospesi dalla soppressione magica.</p>{/if}
            {#if entry.concentration}<p class="shell-hint">Concentrazione</p>{/if}
            {#if entry.modifiers?.length}<p class="shell-hint">{entry.modifiers.map(describeEffectModifier).join(' · ')}</p>{/if}
            {#if entry.duration}<p class="shell-hint">{anchorNames[entry.duration.anchor]} ·
              {participants.find(actor => actor.id === entry.duration?.anchorParticipantId)?.name ?? 'Partecipante da riconciliare'}
            </p>{/if}
            <div class="cb-actions">
              {#if !entry.summonResistance}<button type="button" class="shell-button" onclick={() => open('correct', entry)}>Correggi</button>{/if}
              {#if !participant.characterId && entry.suppressible && session.view?.active?.suppressionSources?.length}
                <button type="button" class="shell-button" onclick={() => open('magicSuppression', entry)}>Soppressione magica</button>
              {/if}
              {#if !entry.summonResistance}
                {#if entry.duration?.status === 'suspended'}
                  <button type="button" class="shell-button shell-plain" disabled={session.view?.active?.phase !== 'running'} onclick={() => open('resumeEffect', entry)}>Riprendi conteggio</button>
                {:else}
                  <button type="button" class="shell-button" disabled={session.view?.active?.phase !== 'running'} onclick={() => open('anchorEffect', entry)}>Imposta durata</button>
                {/if}
                <button type="button" class="shell-button" onclick={() => open('endEffect', entry)}>Termina effetto</button>
              {/if}
              {#if savingThrow}<button type="button" class="shell-button" disabled={session.busy || session.uncertain}
                onclick={() => openSave(entry, savingThrow)}>Registra tiro salvezza</button>{/if}
            </div>
          </details>
        </li>
      {/each}
    </ul>
  {:else}
    <p class="shell-hint">Nessun effetto attivo.</p>
  {/if}
</section>

{#if editing}
  <CompanionDialog {title} busy={session.busy} onclose={close}>
    <p class="cb-dialog-context" tabindex="-1" bind:this={heading}>{participant.name}{effect ? ' · ' + effect.name : ''}</p>
    <CombatCommandStatus {session} onresolved={close} />
    {#if unavailable}
      <p class="shell-hint">Il tiro di fine turno non è più disponibile.</p>
    {:else if stale && !session.busy && !session.uncertain}
      <p class="shell-hint">Lo stato del partecipante è cambiato mentre il comando era aperto.</p>
      <button type="button" class="shell-button" onclick={captureRevision}>Usa lo stato aggiornato</button>
    {/if}
    {#if editing === 'magicPresence'}
      <SuppressionEditor characterId={participant.id} sources={suppressors} creature={true}
        zones={participant.antimagicZones} busy={session.busy || session.uncertain || stale}
        onapply={setSuppression} oncancel={close} />
    {:else if editing === 'magicSuppression'}
      <SuppressionEditor characterId={participant.id} effect={initial} sources={effect ? suppressors : summonSuppressors} summon={!effect}
        zones={participant.magicSuppressedSummon} busy={session.busy || session.uncertain || stale}
        onapply={setSuppression} oncancel={close} />
    {:else if editing === 'apply' || editing === 'correct'}
      {#if !participant.characterId}
        <label class="shell-field">Condizione
          <select bind:value={condition} onchange={resetDefense} disabled={session.busy || session.uncertain}>
            <option value="">Effetto personalizzato</option>
            {#each Object.entries(conditionNames) as [value, label]}<option {value}>{label}</option>{/each}
          </select>
        </label>
      {/if}
      {#if conditionDefenses.length}
        <fieldset class="cb-form" disabled={session.busy || session.uncertain || stale}>
          <legend>Immunità alla condizione</legend>
          <label class="shell-field">Verifica della difesa
            <select bind:value={defenseChoice} onchange={resetDefenseEvidence}>
              <option value="">Usa lo stato dell’incontro</option>
              {#each defenseOptions as [key, option] (key)}<option value={key}>{option.label}</option>{/each}
              <option value="override">Registra una deroga</option>
            </select>
          </label>
          {#if defense?.kind === 'whileEffectActive'}
            <label class="shell-field">Stato dell’effetto
              <select bind:value={effectState}>
                <option value="">Scegli lo stato</option>
                <option value="active">Attivo</option>
                <option value="inactive">Assente o soppresso</option>
              </select>
            </label>
          {:else if defense?.kind === 'exceptRoleSource'}
            <label class="shell-field">Partecipante con il ruolo indicato
              <select bind:value={roleParticipantId}>
                <option value="">Scegli il partecipante</option>
                {#each roleCandidates as entry (entry.id)}<option value={entry.id}>{entry.name}</option>{/each}
              </select>
            </label>
            <label class="shell-field">Partecipante da cui proviene la condizione
              <select bind:value={effectSourceId}>
                <option value="">Scegli l’origine</option>
                {#each participants as entry (entry.id)}<option value={entry.id}>{entry.name}</option>{/each}
              </select>
            </label>
          {/if}
          {#if defense || overrideImmunity}
            <label class="shell-field">{overrideImmunity ? 'Motivo della deroga' : 'Motivo dell’attestazione'}
              <input bind:value={defenseReason} maxlength="500" />
            </label>
          {/if}
        </fieldset>
      {/if}
      <EffectEditor {campaignId} {initial} busy={session.busy || session.uncertain || stale} onapply={apply} oncancel={close}
        canSubmit={canApply} nameSuggestion={conditionNames[condition]} showHeading={false} />
    {:else}
      <form class="cb-form" onsubmit={submit}>
        {#if editing === 'resolveCreatureEffectSave' && opportunity}
          {@const offer = opportunity.physicalSaveOffer}
          {#if offer?.automaticFailure}
            <p>Il tiro salvezza di {abilityLabels[opportunity.ability]} fallisce automaticamente.</p>
          {:else}
            <p>Registra il tiro fisico di {abilityLabels[opportunity.ability]}.</p>
            {#if offer}
              <small>{advantages[offer.mode]}
                {#each [...(offer.bonusDice ?? []), ...(offer.physicalDice?.dice ?? [])] as die}
                  · {die.sign === 'subtract' ? '−' : '+'}{die.count}d{die.sides}
                {/each}
              </small>
            {/if}
            <label class="shell-field">Classe Difficoltà
              <input required type="number" step="1" min="0" max="2147483647" bind:value={saveDc} />
            </label>
            <label class="shell-field">Totale del tiro
              <input required type="number" step="1" min="-2147483648" max="2147483647" bind:value={saveTotal} />
            </label>
          {/if}
        {/if}
        {#if editing === 'anchorEffect'}
          <label class="shell-field">Round residui <input required type="number" min="1" max="999" bind:value={rounds} /></label>
          <label class="shell-field">Finestra di conteggio
            <select bind:value={anchor}>{#each Object.entries(anchorNames) as [key, label]}<option value={key}>{label}</option>{/each}</select>
          </label>
        {/if}
        {#if editing === 'anchorEffect' || editing === 'resumeEffect'}
          {#if editing === 'resumeEffect'}<p class="shell-hint">Il conteggio riprenderà da {effect?.duration?.roundsRemaining} round residui.</p>{/if}
          <label class="shell-field">Partecipante di ancoraggio
            <select bind:value={anchorParticipantId} required>
              <option value="" disabled>Scegli il partecipante</option>
              {#each participants as candidate (candidate.id)}<option value={candidate.id}>{candidate.name}</option>{/each}
            </select>
          </label>
        {/if}
        {#if editing === 'endEffect'}<p class="shell-hint">Verranno rimossi i contributi di questo solo effetto.</p>{/if}
        <button class="shell-button shell-primary" disabled={session.busy || session.uncertain || stale || unavailable
          || ((editing === 'anchorEffect' || editing === 'resumeEffect') && !anchorParticipantId)}>
          {editing === 'endEffect' ? 'Conferma conclusione' : editing === 'resumeEffect' ? 'Riprendi conteggio'
            : editing === 'resolveCreatureEffectSave'
              ? opportunity?.physicalSaveOffer?.automaticFailure ? 'Conferma fallimento' : 'Conferma totale'
              : 'Salva durata'}
        </button>
      </form>
    {/if}
  </CompanionDialog>
{/if}

<style>
  .cb-effect-top { display: flex; justify-content: space-between; gap: .75rem; align-items: baseline; padding-block-start: .45rem; }
  .cb-effect-top div { display: grid; min-width: 0; overflow-wrap: anywhere; }
  .cb-effect-top small { color: var(--muted); }
  .cb-effect-top .expiring { color: var(--accent); font-weight: 700; }
</style>
