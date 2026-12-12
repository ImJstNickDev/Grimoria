<script lang="ts">
  import { onDestroy, tick, untrack } from 'svelte';
  import { latestRequest } from '../../campaigns/view';
  import { builderError } from '../../builder/api';
  import { abilityLabels } from '../../builder/labels';
  import { newCommandId } from '../command';
  import { changeEffects, readEffects, requestEffectSave, type EffectOperation, type EffectView, type RuntimeEffect } from '../effects-api';
  import { lostHitPointAccess, uncertainHitPointResult } from '../hp-api';
  import { ApiError } from '../../ui/api';
  import EffectEditor from './EffectEditor.svelte';
  import EffectHud from './EffectHud.svelte';
  import EffectSource from './EffectSource.svelte';
  import SuppressionEditor from './SuppressionEditor.svelte';
  import ExhaustionCauseEditor from './ExhaustionCauseEditor.svelte';
  import { companionEffect, effectDurationLabel, exhaustionCauseKeys, exhaustionCauseLabels } from './effect-model';

  let {campaignId, characterId, revision, combatRevision = 0, open, onclose, onUpdate, count = $bindable(0)}: {
    campaignId: string; characterId: string; revision: number; combatRevision?: number; open: boolean; count?: number;
    onclose: () => void; onUpdate: (clear?: boolean) => void;
  } = $props();
  const reads = latestRequest();
  const writes = latestRequest();
  let view = $state.raw<EffectView | null>(null);
  let loading = $state(true);
  let busy = $state(false);
  let problem = $state('');
  let feedback = $state('');
  let loadProblem = $state('');
  let saveDc = $state<number | undefined>();
  let circumstance = $state('');
  type EditAction = {
    kind: 'apply' | 'correct' | 'end' | 'endForm' | 'endConcentration' | 'resumeConcentration' | 'requestSave' | 'requestConcentrationCheck'
      | 'recordExhaustionCause' | 'resolveExhaustionCause' | 'setSuppression' | 'liftItemCurse' | 'completeFormConcentration';
    context: EffectView; effect?: RuntimeEffect;
    retry?: {key: string; id: string};
  };
  let action = $state.raw<EditAction | null>(null);
  let opener: HTMLElement | null = null;
  let confirmEnd = $state<HTMLButtonElement>();
  const effects = $derived((view?.effects ?? []).map(companionEffect));
  const sources = $derived(new Map(view?.effects.map(effect => [effect.id, effect.reference])));
  const canResolveExhaustion = $derived(Boolean(view?.canResolveExhaustion ?? view?.canManage));
  const hasExhaustion = $derived(view?.effects.some(effect => effect.exhaustionLevel != null));
  const durationUnits = {
    round: ['round', 'round'], minute: ['minuto', 'minuti'], hour: ['ora', 'ore'],
    day: ['giorno', 'giorni'], week: ['settimana', 'settimane'],
  };
  $effect(() => { count = effects.length + Number(!!view?.concentration); });

  function canAct(kind: EditAction['kind'], current: EffectView) {
    if (kind === 'endConcentration') return current.concentration?.canEnd;
    if (kind === 'completeFormConcentration') return !!current.concentration?.formCompletion;
    if (kind === 'endForm') return current.formExit?.available;
    if (kind === 'resolveExhaustionCause') return current.canResolveExhaustion ?? current.canManage;
    return current.canManage;
  }

  async function refresh(preserveUncertainAttempt = false) {
    const req = reads.begin();
    loading = true;
    loadProblem = '';
    try {
      const current = await readEffects(campaignId, characterId, req.signal);
      if (req.current()) {
        view = current;
        if (action && !canAct(action.kind, current)) action = null;
      }
    } catch (error) {
      if (!req.current()) return;
      if (!preserveUncertainAttempt || lostHitPointAccess(error)) {
        view = null;
        action = null;
      }
      loadProblem = builderError(error, 'Gli effetti della scheda non sono disponibili.');
    } finally {
      if (req.current()) loading = false;
    }
  }

  $effect(() => {
    void campaignId; void characterId; void revision;
    if (open) void combatRevision;
    untrack(() => void refresh());
    return () => reads.cancel();
  });
  $effect(() => {
    if (!open) { action = null; problem = ''; feedback = ''; opener = null; }
  });
  onDestroy(() => writes.cancel());

  async function begin(kind: EditAction['kind'], id?: string) {
    if (!view || loading || busy || !canAct(kind, view)) return;
    opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    problem = '';
    feedback = '';
    saveDc = undefined;
    circumstance = '';
    action = {kind, context: view, effect: view.effects.find(effect => effect.id === id)};
    if (kind === 'end' || kind === 'endConcentration' || kind === 'endForm' || kind === 'completeFormConcentration') {
      await tick(); confirmEnd?.focus();
    }
    else if (kind === 'resumeConcentration' && view.concentration) {
      await commit({kind, concentrationId: view.concentration.id});
    }
  }

  async function finish() {
    const id = action?.effect?.id;
    action = null;
    await tick();
    if (!open) return;
    if (opener?.isConnected) opener.focus({preventScroll: true});
    else {
      const root = document.querySelector('.effects-drawer[open]');
      const target = id && root?.querySelector<HTMLElement>(`[data-effect-id="${CSS.escape(id)}"] summary`);
      (target || root?.querySelector<HTMLElement>('[data-add-effect], .exit'))?.focus({preventScroll: true});
    }
  }

  async function commit(operation: EffectOperation | {kind: 'requestSave'; effect: RuntimeEffect; dc: number}) {
    if (!view || !action || busy || loading || !canAct(operation.kind, view)) return;
    const key = JSON.stringify(operation);
    const edit = action;
    const attempt = edit.retry?.key === key ? edit.retry : {key, id: newCommandId()};
    const req = writes.begin();
    problem = '';
    busy = true;
    try {
      if (operation.kind === 'requestSave') {
        await requestEffectSave(campaignId, characterId, edit.context, operation.effect, operation.dc, attempt.id, req.signal);
      } else {
        await changeEffects(campaignId, characterId, edit.context, operation, attempt.id, req.signal);
      }
      if (!req.current()) return;
      if (operation.kind === 'requestSave') feedback = 'Tiro salvezza inviato su RTDungeon.';
      if (operation.kind === 'requestConcentrationCheck') feedback = 'Tiro ambientale inviato su RTDungeon.';
      if (operation.kind === 'recordExhaustionCause') feedback = 'Circostanza registrata.';
      if (operation.kind === 'resolveExhaustionCause') feedback = 'Risoluzione della causa registrata.';
      if (operation.kind === 'setSuppression') feedback = 'Soppressione aggiornata.';
      onUpdate();
      await refresh();
      await finish();
    } catch (error) {
      if (!req.current()) return;
      if (uncertainHitPointResult(error)) {
        edit.retry = attempt;
        await refresh(true);
      } else delete edit.retry;
      if (lostHitPointAccess(error)) {
        view = null; action = null; onclose(); onUpdate(true);
      } else if (error instanceof ApiError && error.code === 'exhaustion_cause_immune') {
        problem = error.detail ?? 'Un privilegio acquisito impedisce di guadagnare Esaurimento da questa causa.';
      } else {
        const conflict = error instanceof ApiError && error.status === 409;
        if (conflict) { await refresh(); await finish(); }
        problem = conflict ? 'La scheda è cambiata. Controlla gli effetti aggiornati e ripeti l’operazione.'
          : edit.retry ? 'Esito non confermato. Riprova per verificare la stessa operazione.'
          : builderError(error, 'Effetto non aggiornato. Riprova.');
      }
    } finally {
      if (req.current()) busy = false;
    }
  }
</script>

{#if busy}<span hidden data-builder-writing data-pwa-update-blocked></span>{/if}
{#snippet concentrationHeader()}
  {#if view?.concentration}
    {@const concentration = view.concentration}
    <section class="active-concentration" aria-label="Concentrazione attiva">
      <h3>Concentrazione</h3>
      <p>{concentration.title}</p>
      <small>{effectDurationLabel(concentration.duration).label}</small>
      {#if concentration.reference}<EffectSource {campaignId} reference={concentration.reference} {revision} />{/if}
      {#if concentration.canEnd}
        <button type="button" class="shell-button" disabled={busy || loading}
          onclick={() => begin('endConcentration')}>Termina concentrazione</button>
      {/if}
      {#if concentration.formCompletion}
        <button type="button" class="shell-button" disabled={busy || loading}
          onclick={() => begin('completeFormConcentration')}>Stabilizza forma</button>
      {/if}
      {#if view.canManage && concentration.duration?.status === 'suspended'}
        <button type="button" class="shell-button" disabled={busy || loading}
          onclick={() => begin('resumeConcentration')}>Riprendi conteggio</button>
      {/if}
      {#if view.canRequestConcentrationCheck}
        <button type="button" class="shell-button" disabled={busy || loading}
          onclick={() => begin('requestConcentrationCheck')}>Richiedi tiro ambientale</button>
      {/if}
    </section>
  {/if}
{/snippet}
<EffectHud {open} {effects} {onclose} ready={view !== null} editing={!!action}
  activeConcentration={view?.concentration ? concentrationHeader : undefined}>
  {#snippet actions(id: string)}
    {@const reference = sources.get(id)}
    {@const effect = view?.effects.find(row => row.id === id)}
    {@const causes = effect?.exhaustionCauses}
    {@const causeKeys = exhaustionCauseKeys.filter(key => (causes?.[key]?.levels ?? 0) > 0)}
    {@const hasLockedCause = causeKeys.some(key => causes?.[key]?.locked)}
    {#if reference}<EffectSource {campaignId} {reference} {revision} />{/if}
    {#if view?.formExit?.effectId === id}
      <button type="button" class="shell-button" disabled={busy || loading || !view.formExit.available}
        onclick={() => begin('endForm', id)}>Termina forma · Azione bonus</button>
    {/if}
    {#if effect?.magicallySuppressed}<p>Contributi sospesi dalla soppressione magica.</p>{/if}
    {#if causeKeys.length}
      <h4>Cause di Esaurimento</h4>
      <ul class="exhaustion-causes">
        {#each causeKeys as key (key)}
          {@const cause = causes?.[key]}
          {#if cause}
            <li>{exhaustionCauseLabels[key]} · {cause.levels} {cause.levels === 1 ? 'livello' : 'livelli'}
              {#if cause.locked}
                <small>Recupero sospeso{cause.lockedLevels != null
                  ? ` per ${cause.lockedLevels} ${cause.lockedLevels === 1 ? 'livello' : 'livelli'}` : ''}</small>
              {/if}
            </li>
          {/if}
        {/each}
      </ul>
    {/if}
    {#if view?.canManage || canResolveExhaustion && hasLockedCause}
      <div class="effect-actions">
        {#if view?.canManage}
          {#if effect?.itemCurse}
            <button type="button" class="shell-button" disabled={busy || loading} onclick={() => begin('liftItemCurse', id)}>Registra rimozione della maledizione</button>
          {:else if !effect?.summonResistance}
            <button type="button" class="shell-button" disabled={busy || loading} onclick={() => begin('correct', id)}>Correggi effetto</button>
            <button type="button" class="shell-button" disabled={busy || loading} onclick={() => begin('end', id)}>Termina effetto</button>
          {/if}
          {#if effect?.suppressible && view.suppressionSources?.length}
            <button type="button" class="shell-button" disabled={busy || loading} onclick={() => begin('setSuppression', id)}>Soppressione magica</button>
          {/if}
          {#if effect?.endOnSave?.available && view.sessionId}
            <button type="button" class="shell-button" disabled={busy || loading} onclick={() => begin('requestSave', id)}>Richiedi tiro salvezza</button>
          {/if}
          {#if effect?.exhaustionLevel != null && view.sessionId}
            <button type="button" class="shell-button" disabled={busy || loading} onclick={() => begin('recordExhaustionCause', id)}>Registra una causa</button>
          {/if}
        {/if}
        {#if canResolveExhaustion && view?.sessionId && hasLockedCause}
          <button type="button" class="shell-button" disabled={busy || loading} onclick={() => begin('resolveExhaustionCause', id)}>Risolvi una causa</button>
        {/if}
      </div>
    {/if}
  {/snippet}
  {#snippet management()}
    {#if loadProblem}
      <p class="campaign-problem" role="alert">{loadProblem}</p>
      <button type="button" class="shell-button" onclick={() => refresh(!!action?.retry)}>Ricarica effetti</button>
    {:else if loading && !view}<p role="status">Caricamento effetti…</p>{/if}
    {#if problem && action?.kind !== 'recordExhaustionCause' && action?.kind !== 'resolveExhaustionCause'}
      <p class="campaign-problem" role="alert">{problem}</p>
    {/if}
    {#if feedback}<p role="status">{feedback}</p>{/if}
    {#if view?.magicBlocked}
      <p>{view.magicActionBlocked ? 'Lancio di incantesimi e azioni Magia sospesi nella zona.' : 'Lancio di incantesimi sospeso nella zona.'}</p>
    {/if}
    {#if action?.kind === 'endForm' && action.context.formExit}
      {@const exit = action.context.formExit}
      <h3>Terminare la forma?</h3>
      <p>Il personaggio spende la propria azione bonus per tornare alla forma originale.</p>
      <div class="effect-actions">
        <button type="button" class="shell-button shell-primary" bind:this={confirmEnd} disabled={busy || loading}
          onclick={() => commit({kind: 'endForm', effectId: exit.effectId, expectedTurn: exit.expectedTurn, confirmedAtTable: !exit.expectedTurn})}>Conferma azione bonus</button>
        <button type="button" class="shell-button" disabled={busy} onclick={finish}>Annulla</button>
      </div>
    {:else if action?.kind === 'completeFormConcentration' && action.context.concentration?.formCompletion}
      {@const concentration = action.context.concentration}
      {@const completion = concentration.formCompletion}
      {#if completion}
        <h3>Stabilizzare la forma?</h3>
        <p>Attesta {completion.amount} {durationUnits[completion.unit][Number(completion.amount !== 1)]} di concentrazione ininterrotta. La forma può essere dissolta dopo la conferma.</p>
        <div class="effect-actions">
          <button type="button" class="shell-button shell-primary" bind:this={confirmEnd} disabled={busy || loading}
            onclick={() => commit({kind: 'completeFormConcentration', concentrationId: concentration.id, maintainedRounds: completion.rounds, confirmedAtTable: true})}>Conferma durata completa</button>
          <button type="button" class="shell-button" disabled={busy} onclick={finish}>Annulla</button>
        </div>
      {/if}
    {:else if action?.kind === 'endConcentration' && action.context.concentration}
      {@const concentration = action.context.concentration}
      <h3>Terminare {concentration.title}?</h3>
      <p>Gli effetti legati a questa concentrazione termineranno.</p>
      <div class="effect-actions">
        <button type="button" class="shell-button shell-primary" bind:this={confirmEnd} disabled={busy || loading}
          onclick={() => commit({kind: 'endConcentration', concentrationId: concentration.id})}>Conferma termine</button>
        <button type="button" class="shell-button" disabled={busy} onclick={finish}>Annulla</button>
      </div>
    {:else if action?.kind === 'requestConcentrationCheck' && action.context.concentration && view?.canRequestConcentrationCheck}
      {@const id = action.context.concentration.id}
      <form onsubmit={(e) => {
        e.preventDefault();
        if (saveDc !== undefined && Number.isInteger(saveDc) && saveDc > 0 && circumstance.trim()) {
          void commit({kind: 'requestConcentrationCheck', concentrationId: id, dc: saveDc, circumstance: circumstance.trim()});
        }
      }}>
        <h3>Tiro di concentrazione</h3>
        <label class="shell-field">Circostanza ambientale
          <textarea required maxlength="400" bind:value={circumstance}></textarea>
        </label>
        <label class="shell-field">Classe Difficoltà
          <input type="number" step="1" min="1" max="2147483647" required bind:value={saveDc} />
        </label>
        <div class="effect-actions">
          <button type="submit" class="shell-button shell-primary" disabled={busy || loading}>Invia tiro ambientale</button>
          <button type="button" class="shell-button" disabled={busy} onclick={finish}>Annulla</button>
        </div>
      </form>
    {:else if view && action && (action.kind === 'recordExhaustionCause' || action.kind === 'resolveExhaustionCause') && canAct(action.kind, view)}
      <ExhaustionCauseEditor kind={action.kind} effect={action.effect} sources={view.exhaustionSources ?? []}
        busy={busy || loading} {problem} oncancel={finish} onapply={commit} />
    {:else if view?.canManage}
      {#if action?.kind === 'setSuppression' && action.context.suppressionSources?.length}
        <SuppressionEditor {characterId} effect={action.effect} sources={action.context.suppressionSources}
          items={action.context.suppressibleItems} zones={action.context.suppressingZones}
          busy={busy || loading} oncancel={finish} onapply={commit} />
      {:else if action?.kind === 'liftItemCurse' && action.effect?.itemCurse}
        {@const effectId = action.effect.id}
        <form onsubmit={event => {
          event.preventDefault();
          if (circumstance.trim()) void commit({kind: 'liftItemCurse', effectId, reason: circumstance.trim()});
        }}>
          <h3>Rimozione della maledizione</h3>
          <label class="shell-field">Magia o decisione del Dungeon Master
            <textarea required maxlength="400" bind:value={circumstance}></textarea>
          </label>
          <div class="effect-actions">
            <button type="submit" class="shell-button shell-primary" disabled={busy || loading}>Registra rimozione</button>
            <button type="button" class="shell-button" disabled={busy} onclick={finish}>Annulla</button>
          </div>
        </form>
      {:else if action?.kind === 'end' && action.effect}
        {@const effectId = action.effect.id}
        <h3>Terminare {action.effect.name}?</h3>
        <div class="effect-actions">
          <button type="button" class="shell-button" bind:this={confirmEnd} disabled={busy || loading} onclick={() => commit({kind: 'end', effectId})}>Conferma termine</button>
          <button type="button" class="shell-button" disabled={busy} onclick={finish}>Annulla</button>
        </div>
      {:else if action?.kind === 'requestSave' && action.effect?.endOnSave}
        {@const effect = action.effect}
        <form onsubmit={(e) => {
          e.preventDefault();
          if (saveDc !== undefined && Number.isInteger(saveDc)) void commit({kind: 'requestSave', effect, dc: saveDc});
        }}>
          <h3>{effect.name}</h3>
          <p>Richiedi il tiro di {abilityLabels[action.effect.endOnSave.ability]} alla fine del turno del bersaglio.</p>
          <label>Classe Difficoltà
            <input type="number" step="1" min="0" max="2147483647" required bind:value={saveDc} />
          </label>
          <div class="effect-actions">
            <button type="submit" class="shell-button shell-primary" disabled={busy || loading}>Invia tiro di fine turno</button>
            <button type="button" class="shell-button" disabled={busy} onclick={finish}>Annulla</button>
          </div>
        </form>
      {:else if action && action.kind !== 'resumeConcentration'}
        <EffectEditor {campaignId} initial={action.effect} busy={busy || loading} oncancel={finish}
          concentrationTargets={view.concentrationTargets} exhaustionSources={view.exhaustionSources}
          activeEffects={view.effects}
          onapply={(effect) => commit(action?.effect ? {kind: 'correct', effectId: action.effect.id, effect} : {kind: 'apply', effect})} />
      {:else}
        <div class="effect-actions">
          <button type="button" class="shell-button" data-add-effect disabled={busy || loading} onclick={() => begin('apply')}>Applica effetto</button>
          {#if view.suppressionSources?.length}
            <button type="button" class="shell-button" disabled={busy || loading} onclick={() => begin('setSuppression')}>Attesta posizione in una zona</button>
          {/if}
          {#if !hasExhaustion && view.sessionId && view.exhaustionSources?.length}
            <button type="button" class="shell-button" disabled={busy || loading} onclick={() => begin('recordExhaustionCause')}>Registra causa di Esaurimento</button>
          {/if}
        </div>
      {/if}
    {/if}
  {/snippet}
</EffectHud>

<style>
  .active-concentration{display:grid;gap:.45rem;padding:.78rem .75rem;margin-block-end:var(--space-3);
    background:var(--raised);border:1px solid var(--border);border-inline-start:2px solid var(--concentration);border-radius:var(--radius-control)}
  .active-concentration h3{margin:0;color:var(--concentration);font:625 var(--label-size)/1.2 var(--sans)}
  .active-concentration p{margin:0;font:1.24rem/1.2 var(--heading)}
  .active-concentration button{justify-self:start}
  .exhaustion-causes small{display:block;color:var(--muted)}
  .effect-actions { display: flex; flex-wrap: wrap; align-items: center; gap: var(--space-2); margin-block: var(--space-3); }
</style>
