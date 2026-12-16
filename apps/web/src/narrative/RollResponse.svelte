<script lang="ts">
  import Icon from '../ui/Icon.svelte';
  import { abilityLabels, skillLabels } from '../builder/labels';
  import { getNarrativeDrafts } from './drafts';
  import { campaignDate } from '../campaigns/api';
  import { signed } from '../game/runtime/model';
  import NumberKeypad from '../game/runtime/NumberKeypad.svelte';
  import D20Substitution from './D20Substitution.svelte';
  import { resolveSpellRecognition } from '../game/magic/api';
  import { newCommandId } from '../game/command';
  import SpellFacts from '../game/magic/SpellFacts.svelte';
  import { readEntry, type CatalogDetail } from '../catalog/api';
  import { api } from '../ui/api';
  import { observeReading } from './reading';
  import { commandWriter, message, narrativePath } from './api';
  import { advantages, rollTypes, type Roll, type RollPerson } from './rolls';
  let {
    campaignId,
    epoch,
    roll,
    isDm,
    onUpdate,
  }: { campaignId: string; epoch: string; roll: Roll; isDm: boolean; onUpdate: () => void } = $props();
  let active = $state(''),
    value = $state<number>(),
    busy = $state(false),
    error = $state(''),
    status = $state('');
  let spellOpen = $state(false);
  let spellDetail = $state<CatalogDetail>();
  let attackDecision = $state<'' | 'miss' | 'hit' | 'critical'>('');
  let editingOutcome = $state(false);
  let article = $state<HTMLElement>();
  $effect(() => {
    const node = article,
      request = roll,
      id = campaignId;
    if (!node || isDm || !request.recipients.some((r) => !r.readAt)) return;
    return observeReading(
      node,
      () => api(narrativePath(id) + '/rolls/' + request.id + '/receipt', { method: 'PUT', body: {} }),
      (e) => (error = message(e)),
    );
  });
  const drafts = getNarrativeDrafts();
  // Two surfaces can show the same request. Store only explicitly typed input.
  function edit(r: RollPerson) {
    active = targetId(r);
    value = isDm ? (r.total ?? undefined) : undefined;
    error = '';
    status = '';
    const saved = drafts.totals.get(roll.id);
    const physicalDiceToken = r.physicalDice?.token;
    if (saved?.active === targetId(r) && saved.helpId === r.helpId
        && saved.physicalDiceToken === physicalDiceToken) value = saved.value;
    drafts.totals.set(roll.id, { active, value, helpId: r.helpId, physicalDiceToken });
  }
  function changeValue(n: number | undefined) {
    value = n;
    const recipient = roll.recipients.find(r => targetId(r) === active);
    drafts.totals.set(roll.id, {
      active, value, helpId: recipient?.helpId, physicalDiceToken: recipient?.physicalDice?.token,
    });
  }
  function clear() {
    drafts.totals.delete(roll.id);
    active = '';
    value = undefined;
  }
  $effect(() => {
    const saved = drafts.totals.get(roll.id);
    active = saved?.active ?? '';
    const recipient = roll.recipients.find(r => targetId(r) === saved?.active);
    if (saved && recipient?.status === 'pending' &&
        (saved.helpId !== recipient.helpId || saved.physicalDiceToken !== recipient.physicalDice?.token)) {
      drafts.totals.set(roll.id, {
        active: saved.active, helpId: recipient.helpId, physicalDiceToken: recipient.physicalDice?.token,
      });
      value = undefined;
      status = 'I modificatori sono cambiati. Verificali e inserisci di nuovo il totale.';
    } else value = saved?.value;
  });
  const write = commandWriter();
  const statName = $derived.by(() => {
    if (!roll.stat) return '';
    const key = roll.stat.split('.')[1];
    if (roll.kind === 'skill') return skillLabels.find(([id]) => id === key)?.[2] ?? '';
    if ((roll.kind === 'ability' || roll.kind === 'save') && Object.hasOwn(abilityLabels, key))
      return abilityLabels[key as keyof typeof abilityLabels];
    return '';
  });
  const attackOutcomes = { miss: 'Mancato', hit: 'Colpito', critical: 'Colpo critico' };
  const states = {
    pending: 'In attesa',
    answered: 'Risposta registrata',
    cancelled: 'Annullata',
    expired: 'Scaduta',
  };
  const targetId = (recipient: RollPerson) => recipient.participantId ?? recipient.characterId;
  $effect(() => {
    const spell = roll.spellRecognition?.spell;
    const campaign = campaignId;
    spellDetail = undefined;
    if (!spellOpen || !spell) return;
    const controller = new AbortController();
    void readEntry(campaign, spell, undefined, controller.signal).then(result => {
      if (!controller.signal.aborted) spellDetail = result;
    }).catch(cause => {
      if (!controller.signal.aborted) error = message(cause);
    });
    return () => controller.abort();
  });
  async function resolveRecognition(person: RollPerson) {
    if (!isDm || busy || !person.characterId || !roll.sessionId) return;
    busy = true;
    error = '';
    try {
      await resolveSpellRecognition(campaignId, person.characterId, roll.id, epoch,
        roll.sessionId, person.revision, newCommandId());
      status = 'Esito della prova confermato.';
    } catch (cause) {
      error = message(cause);
    } finally {
      busy = false;
      onUpdate();
    }
  }
  async function submit(action: 'answer' | 'correct' | 'cancel' | 'confirmFailure' | 'resolveEffectSave' | 'resolveAttack', r: RollPerson,
      concentrationOutcome?: 'retained' | 'lost') {
    const total = concentrationOutcome && active !== targetId(r) ? r.total : value;
    const needsTotal = action === 'answer' || action === 'correct';
    if (busy || (needsTotal && !Number.isSafeInteger(total)) || (action === 'resolveAttack' && !attackDecision)) return;
    if (action === 'cancel' && !window.confirm('Annullare la richiesta per ' + r.name + '?')) return;
    busy = true;
    error = '';
    status = '';
    try {
      await write(campaignId, '/rolls/' + roll.id + '/' + targetId(r), 'PUT', epoch, {
        expectedRevision: r.revision,
        expectedHelpId: needsTotal && r.status === 'pending' ? r.helpId : undefined,
        expectedPhysicalDice: needsTotal && r.status === 'pending'
          ? drafts.totals.get(roll.id)?.physicalDiceToken : undefined,
        action,
        total: needsTotal ? total : undefined,
        concentrationOutcome,
        attackHit: action === 'resolveAttack' ? attackDecision !== 'miss' : undefined,
        attackCritical: action === 'resolveAttack' && attackDecision === 'critical' ? true : undefined,
      });
      clear();
      attackDecision = '';
      editingOutcome = false;
      status = action === 'cancel' ? 'Richiesta annullata.'
        : action === 'confirmFailure' ? 'Fallimento automatico registrato.'
        : action === 'resolveEffectSave' ? 'Esito del tiro salvezza confermato.'
        : action === 'resolveAttack' ? 'Esito del tiro per colpire registrato.' : 'Totale registrato.';
      onUpdate();
    } catch (e) {
      error = message(e);
      onUpdate();
    } finally {
      busy = false;
    }
  }
</script>

<article class="n-roll" class:n-initiative={roll.kind === 'initiative'} bind:this={article}>
  <header>
    <span class="n-meta n-roll-type">
      <Icon name="hit-die-d12" size={22} />{rollTypes[roll.kind]}{statName ? ' · ' + statName : ''}
    </span>
    <h3>{roll.label}</h3>
  </header>
  {#if roll.instructions}<p class="n-prose n-plain">{roll.instructions}</p>{/if}
  {#if roll.spellRecognition?.spellName}
    <details bind:open={spellOpen}>
      <summary>Incantesimo identificato · {roll.spellRecognition.spellName}</summary>
      {#if spellDetail}
        <p class="n-meta">{spellDetail.sourceName}</p>
        {#if spellDetail.description}<p class="n-prose n-plain" lang={spellDetail.language}>{spellDetail.description}</p>{/if}
        <SpellFacts data={spellDetail.data} />
      {/if}
    </details>
  {:else if isDm && roll.spellRecognition?.success != null}
    <p>{roll.spellRecognition.success ? 'Incantesimo identificato' : 'Incantesimo non identificato'}</p>
  {/if}
  {#if roll.weaponDamageBonus != null}<p>Bonus dell’arma al danno del colpo · <strong>+{roll.weaponDamageBonus}</strong></p>{/if}
  {#if isDm && roll.attackTargetName}<p>Bersaglio · <strong>{roll.attackTargetName}</strong></p>{/if}
  {#if isDm && roll.attackContext?.redirectedFrom}
    <p>{roll.attackContext.missileAttraction?.kind === 'nearby'
      ? 'Bersaglio imposto dalla maledizione.' : 'Bersaglio cambiato dalla reazione dello scudo.'}</p>
  {/if}
  {#if isDm && roll.attackContext?.contextualArmorClass}
    <p>CA per questo attacco · <strong>{roll.attackContext.contextualArmorClass.value}</strong>
      <small>Contributo contestuale {roll.attackContext.contextualArmorClass.bonus >= 0 ? '+' : ''}{roll.attackContext.contextualArmorClass.bonus}</small>
    </p>
  {/if}
  {#if isDm && roll.attackContext && (roll.attackContext.withinFiveFeet !== undefined
    || roll.attackContext.attackerSeesTarget !== undefined || roll.attackContext.targetSeesAttacker !== undefined
    || roll.attackContext.grappleSource || roll.attackContext.attackMode
    || roll.attackContext.targetShieldHeld !== undefined)}
    <details class="n-attack-context">
      <summary>Circostanze attestate</summary>
      <ul>
        {#if roll.attackContext.attackMode}<li>{roll.attackContext.attackMode === 'ranged'
          ? 'Attacco a distanza' : 'Attacco in mischia'}</li>{/if}
        {#if roll.attackContext.targetShieldHeld !== undefined}<li>{roll.attackContext.targetShieldHeld
          ? 'Il bersaglio impugna lo scudo equipaggiato' : 'Il bersaglio non impugna lo scudo equipaggiato'}</li>{/if}
        {#if roll.attackContext.withinFiveFeet !== undefined}<li>{roll.attackContext.withinFiveFeet
          ? 'Bersaglio entro 5 piedi' : 'Bersaglio oltre 5 piedi'}</li>{/if}
        {#if roll.attackContext.attackerSeesTarget !== undefined}<li>{roll.attackContext.attackerSeesTarget
          ? 'L’attaccante vede il bersaglio' : 'L’attaccante non vede il bersaglio'}</li>{/if}
        {#if roll.attackContext.targetSeesAttacker !== undefined}<li>{roll.attackContext.targetSeesAttacker
          ? 'Il bersaglio vede l’attaccante' : 'Il bersaglio non vede l’attaccante'}</li>{/if}
        {#if roll.attackContext.grappleSource}<li>{roll.attackContext.grappleSource === 'targetOnly'
          ? 'Attaccante afferrato soltanto dal bersaglio' : 'Attaccante afferrato da almeno un’altra creatura'}</li>{/if}
      </ul>
    </details>
  {/if}
  <p class="n-roll-mode">
    {#if roll.recipients.every(r => !r.mode)}{advantages[roll.mode]}{/if}{roll.dc != null ? ' · CD ' + roll.dc : ''}{roll.deadline
      ? ' · Scade ' + campaignDate.format(new Date(roll.deadline))
      : ''}
  </p>
  {#each roll.recipients as r (targetId(r))}
    {@const noPhysicalTotal = r.canConfirmAutomaticFailure || (r.automaticFailure && r.status === 'answered' && r.total === null)}
    <div class="n-roll-recipient">
      {#if isDm}<strong>{r.name}</strong>{/if}
      <p>{states[r.status]}{r.total != null ? ' · Totale ' + r.total : ''}</p>
      {#if r.substitutedD20 != null}<small>d20 sostituito · {r.substitutedD20}</small>{/if}
      {#if roll.recipients.some(person => person.mode)}<small>{advantages[r.mode ?? roll.mode]}</small>{/if}
      {#if r.helpId || r.helpApplied}<small>{r.helpApplied ? 'Aiuto utilizzato' : 'Aiuto applicabile a questo tiro'}</small>{/if}
      {#if r.concentrationOutcome}<small>{r.concentrationOutcome === 'retained'
        ? 'Concentrazione mantenuta' : 'Concentrazione interrotta'}</small>{/if}
      {#if isDm && r.concentrationTrigger === 'environment'}<small>Evento ambientale</small>{/if}
      {#if isDm && r.attackOutcome}<small>
        Esito al tavolo · {attackOutcomes[r.attackOutcome]}{r.attackCriticalCause === 'condition' ? ' per una condizione del bersaglio' : ''}
      </small>{/if}
      {#if isDm && r.canResolveAttack && active !== targetId(r) && (!r.attackOutcome || editingOutcome)}
        <form class="n-answer" onsubmit={event => {
          event.preventDefault();
          void submit('resolveAttack', r);
        }}>
          <label>
            Esito al tavolo
            <select bind:value={attackDecision} required>
              <option value="">Scegli l’esito</option>
              {#if r.substitutedD20 !== 20}<option value="miss">Mancato</option>{/if}
              {#if r.substitutedD20 !== 1 && r.substitutedD20 !== 20}<option value="hit">Colpito</option>{/if}
              {#if r.substitutedD20 !== 1}<option value="critical">Colpo critico attestato</option>{/if}
            </select>
          </label>
          <div class="n-actions">
            <button type="submit" class="n-primary" disabled={busy || !attackDecision}>Conferma esito del tiro per colpire</button>
            {#if editingOutcome}<button type="button" disabled={busy} onclick={() => {
              editingOutcome = false;
              attackDecision = '';
            }}>Annulla correzione esito</button>{/if}
          </div>
        </form>
      {:else if isDm && r.canResolveAttack && r.attackOutcome && active !== targetId(r)}
        <div class="n-actions">
          <button type="button" disabled={busy} onclick={() => (editingOutcome = true)}>Correggi esito</button>
        </div>
      {/if}
      {#if r.effectSaveOutcome}<small>{r.effectSaveOutcome === 'ended'
        ? 'Effetto terminato' : 'Effetto ancora attivo'}</small>{/if}
      {#if r.canResolveEffectSave && active !== targetId(r)}
        <div class="n-actions">
          <button type="button" class="n-primary" disabled={busy}
            onclick={() => submit('resolveEffectSave', r)}>Conferma esito del tiro salvezza</button>
        </div>
      {/if}
      {#if isDm && roll.spellRecognition?.canResolve && r.status === 'answered' && active !== targetId(r)}
        <div class="n-actions">
          <button type="button" class="n-primary" disabled={busy}
            onclick={() => resolveRecognition(r)}>Conferma esito dell’identificazione</button>
        </div>
      {/if}
      {#if r.automaticFailure && (r.status === 'pending' || r.status === 'answered')}
        <small>{r.canConfirmAutomaticFailure || (r.status === 'answered' && r.total === null)
          ? 'Fallimento automatico'
          : 'La condizione causa un fallimento automatico. Consulta Il Dungeon Master.'}</small>
      {/if}
      {#if isDm && r.status === 'answered' && r.concentrationActive && active !== targetId(r)}
        <div class="n-actions">
          <button type="button" disabled={busy} onclick={() => submit('correct', r, 'retained')}>Mantieni la concentrazione</button>
          <button type="button" disabled={busy} onclick={() => submit('correct', r, 'lost')}>Interrompi la concentrazione</button>
        </div>
      {/if}
      {#if isDm && r.status === 'pending'}<small>
          {r.readAt ? 'Aperta' : r.deliveredAt ? 'Consegnata' : 'Inviata'}
        </small>{/if}
      <div class="n-roll-modifier">
        Modificatore {#if r.modifier == null}da verificare al tavolo{:else}<strong>
            {signed(r.modifier)}
          </strong>{/if}
        {#each r.bonusDice ?? [] as die}
          <strong>{die.sign === 'subtract' ? '−' : '+'}{die.count}d{die.sides}</strong>
        {/each}
        {#if r.physicalDice}
          {#each r.physicalDice.dice as die}
            <strong>{die.sign === 'subtract' ? '−' : '+'}{die.count}d{die.sides}</strong>
          {/each}
          <small>Dadi fisici da includere una volta nel totale.</small>
        {/if}
      </div>
      {#if isDm && typeof r.suggestedSuccess === 'boolean'}<small>
          Esito suggerito · {r.suggestedSuccess ? 'Successo' : 'Fallimento'}
        </small>{/if}
      {#if isDm && r.characterId && r.status === 'pending' && roll.sessionId && !noPhysicalTotal && !r.physicalDice
          && ['ability', 'skill', 'save', 'attack'].includes(roll.kind)}
        <D20Substitution {campaignId} {epoch} rollId={roll.id} targetId={r.characterId}
          targetRevision={r.revision} {onUpdate} />
      {/if}
      {#if !noPhysicalTotal && r.substitutedD20 == null && active === targetId(r) && (r.status === 'pending' || (isDm && r.status === 'answered'))}
        <div class="n-answer" data-pwa-update-blocked>
          {#if isDm && r.attackOutcome}<small>Correggendo il totale, l’esito va confermato di nuovo.</small>{/if}
          <NumberKeypad
            label="Totale del tiro fisico, modificatori inclusi"
            min={-2147483648}
            max={2147483647}
            {value}
            onchange={changeValue}
          />
          <div class="n-actions">
            <button
              type="button"
              class="n-primary"
              disabled={busy || value === undefined}
              onclick={() => submit(isDm ? 'correct' : 'answer', r)}
            >
              {isDm ? 'Conferma correzione' : 'Invia totale'}
            </button>
            <button type="button" disabled={busy} onclick={clear}>Annulla inserimento</button>
          </div>
        </div>
      {:else}
        <div class="n-actions">
          {#if !noPhysicalTotal && r.substitutedD20 == null && ((!isDm && r.status === 'pending') || (isDm && (r.status === 'answered' || (r.status === 'pending' && (roll.reason === 'concentration' || r.effectSave)))))}<button
              type="button"
              onclick={() => edit(r)}
            >
              {isDm ? 'Correggi totale' : 'Inserisci totale'}
            </button>{/if}
          {#if isDm && r.canConfirmAutomaticFailure}<button
              type="button"
              class="n-primary"
              disabled={busy}
              onclick={() => submit('confirmFailure', r)}
            >
              Conferma fallimento automatico
            </button>{/if}
          {#if isDm && r.status === 'pending'}<button
              disabled={busy}
              type="button"
              onclick={() => submit('cancel', r)}
            >
              Annulla richiesta
            </button>{/if}
        </div>
      {/if}
    </div>
  {/each}
  {#if status}<p role="status">{status}</p>{/if}{#if error}<p class="campaign-problem" role="alert">{error}</p>{/if}
</article>

<style>
  .n-attack-context {
    margin-block: 0.35rem 0.75rem;
    color: var(--muted);
  }
  .n-attack-context summary { cursor: pointer; }
  .n-attack-context ul { margin-block: 0.35rem; padding-inline-start: 1.15rem; }
</style>
