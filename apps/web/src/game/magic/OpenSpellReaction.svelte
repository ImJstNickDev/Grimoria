<script lang="ts">
  import type { EntryRef } from '../../builder/api';
  import { ApiError, errorMessage } from '../../ui/api';
  import type { HitPointContext } from '../hp-model';
  import { uncertainHitPointResult } from '../hp-api';
  import { newCommandId } from '../command';
  import {
    readDungeonMasterCasts, readProjectileReactionOrigins, spellReactionCommand, spellReference, type CastRecord, type SpellReactionTrigger,
  } from './api';
  import { castRank, castStatus, castingTerms, reactionTriggers } from './presentation';

  let {campaignId, characterId, spell, triggers, context, revision, requiresObservableComponent, onUpdate}: {
    campaignId: string; characterId: string; spell: EntryRef; triggers: SpellReactionTrigger[]; context: HitPointContext;
    revision: number; requiresObservableComponent: boolean; onUpdate: () => void;
  } = $props();

  let expanded = $state(false);
  let picked = $state<SpellReactionTrigger | ''>('');
  let proposed = $state<CastRecord[]>([]);
  let origin = $state('');
  let level = $state<number | undefined>();
  let loading = $state(false);
  let loadFailed = $state(false);
  let reload = $state(0);
  let busy = $state(false);
  let message = $state('');
  let error = $state('');
  const trigger = $derived(picked || triggers[0]);
  const originDetails = $derived(proposed.find(row => row.id === origin));
  const castTimeLabel = new Intl.DateTimeFormat('it-IT', {timeStyle: 'medium'});
  const needsOrigin = $derived(trigger === 'observedCast' || trigger === 'magicMissile');
  const validLevel = $derived(level != null && Number.isInteger(level) && level >= 0 && level <= 9);
  const maySubmit = $derived(!busy && !!trigger && (!needsOrigin
    || (originDetails && !loading) || (trigger === 'observedCast' ? !origin && validLevel : origin === 'table')));

  $effect(() => {
    const campaign = campaignId;
    const target = characterId;
    const observable = requiresObservableComponent;
    const event = trigger;
    void revision; void reload;
    if (!expanded || !needsOrigin) return;
    const ctl = new AbortController();
    loading = true;
    loadFailed = false;
    const origins = event === 'magicMissile' ? readProjectileReactionOrigins(campaign, target, ctl.signal) : null;
    void Promise.all([readDungeonMasterCasts(campaign, ctl.signal), origins]).then(([result, eligibility]) => {
      if (ctl.signal.aborted) return;
      const eligible = new Set(eligibility?.projectileOrigins ?? []);
      proposed = result.casts.filter(row => event === 'magicMissile'
        ? eligible.has(row.id)
        : (row.status === 'announced' || row.status === 'casting') && row.characterId !== target
          && (!observable || castingTerms(row.preview.option.components ?? {})));
      if (origin && origin !== 'table' && !proposed.some(row => row.id === origin)) origin = '';
    }).catch(() => {
      if (!ctl.signal.aborted) {
        proposed = [];
        loadFailed = true;
      }
    }).finally(() => { if (!ctl.signal.aborted) loading = false; });
    return () => ctl.abort();
  });

  function projectileLabel(row: CastRecord) {
    const timestamp = row.castAt ? Date.parse(row.castAt) : NaN;
    return [Number.isFinite(timestamp) ? castTimeLabel.format(timestamp) : '', row.characterName,
      row.preview.option.spellName, castRank(row.preview.option.level)].filter(Boolean).join(' · ');
  }

  async function submit() {
    if (!maySubmit || !context.sessionId || !trigger) return;
    busy = true;
    error = '';
    message = '';
    const commandId = newCommandId();
    const operation = {kind: 'open', trigger, spell:spellReference(spell),
      originalLevel: trigger === 'observedCast' && !originDetails ? level : undefined, originCastId: originDetails?.id} as const;
    const send = () => spellReactionCommand(campaignId, characterId, context, operation, commandId);
    try {
      try { await send(); } catch (cause) {
        if (!uncertainHitPointResult(cause)) throw cause;
        await send();
      }
      message = 'Opportunità di reazione inviata al giocatore.';
      expanded = false;
      origin = '';
      level = undefined;
      onUpdate();
    } catch (cause) {
      error = cause instanceof ApiError && cause.detail ? cause.detail : errorMessage(cause, 'Impossibile proporre la reazione.');
    } finally {
      busy = false;
    }
  }
</script>

{#if triggers.length && context.sessionId}
  <details class="reaction" bind:open={expanded}>
    <summary>Proponi una reazione</summary>
    {#if trigger !== 'magicMissile'}<p>Indica l’evento già osservato al tavolo.</p>{/if}
    {#if triggers.length > 1}
      <label>Evento
        <select value={trigger} onchange={event => {
          picked = event.currentTarget.value as SpellReactionTrigger;
          level = undefined; origin = ''; proposed = [];
        }}>
          {#each triggers as value (value)}<option value={value}>{reactionTriggers[value]}</option>{/each}
        </select>
      </label>
    {:else if trigger !== 'observedCast'}<p><strong>{reactionTriggers[trigger]}</strong></p>{/if}
    {#if trigger === 'observedCast'}
      {#if proposed.length}
        <label>Lancio osservato
          <select aria-label="Lancio osservato" bind:value={origin}>
            <option value="">Lancio dichiarato al tavolo</option>
            {#each proposed as row (row.id)}
              <option value={row.id}>{row.characterName} · {row.preview.option.spellName} · {castRank(row.preview.option.level)} · {castStatus(row.status)}</option>
            {/each}
          </select>
        </label>
      {:else if loading}<p role="status">Lettura dei lanci annunciati e in corso…</p>{/if}
      {#if originDetails}
        <p class="origin-status">{castStatus(originDetails.status)} · {castRank(originDetails.preview.option.level)}</p>
      {:else}
        {#if requiresObservableComponent}<p>Per un lancio dichiarato al tavolo, verifica di averne osservato almeno una componente.</p>{/if}
        <label>Livello del lancio osservato
          <input type="number" step="1" min="0" max="9" bind:value={level} />
        </label>
      {/if}
    {:else if trigger === 'magicMissile'}
      <label>Origine dei dardi
        <select aria-label="Origine dei dardi" bind:value={origin}>
          <option value="" disabled>Scegli il lancio o l’evento al tavolo</option>
          <option value="table">Dardi dichiarati al tavolo</option>
          {#each proposed as row (row.id)}
            <option value={row.id}>{projectileLabel(row)}</option>
          {/each}
        </select>
      </label>
      {#if loading}<p role="status">Lettura dei lanci di dardi…</p>
      {:else if !loadFailed && !proposed.length}<p>Nessun lancio di dardi collegabile.</p>{/if}
      {#if origin === 'table'}<p>La protezione vale per l’evento che stai risolvendo al tavolo.</p>
      {:else if originDetails}
        <p class="origin-status"><strong>{originDetails.preview.option.spellName}</strong> · {castRank(originDetails.preview.option.level)}
          {#if originDetails.preview.targets.length}<br />Bersagli · {originDetails.preview.targets.map(target => target.name).join(' · ')}{/if}</p>
      {/if}
    {/if}
    {#if needsOrigin && loadFailed}<div class="origin-error">
      <p role="status">Elenco dei lanci temporaneamente non disponibile.</p>
      <button type="button" class="shell-button" onclick={() => reload++}>Ricarica lanci</button>
    </div>{/if}
    {#if error}<p class="campaign-problem" role="alert">{error}</p>{/if}
    <div class="reaction-action"><button type="button" class="shell-button shell-primary" disabled={!maySubmit} onclick={submit}>Invia opportunità</button></div>
  </details>
  {#if message}<p role="status">{message}</p>{/if}
{/if}

<style>
  .reaction{padding:.68rem .75rem;border:1px solid var(--border);border-radius:var(--radius-control)}
  summary{cursor:pointer;color:var(--accent);font-weight:620}
  label{display:grid;gap:.22rem;margin:.5rem 0;font-size:var(--label-size)}
  select,input{width:100%;min-width:0;min-height:var(--control-min);padding:.4rem .55rem;
    color:var(--ink);background:var(--bg);border:1px solid var(--border-strong);border-radius:var(--radius-control);
    font:inherit}
  p{color:var(--muted);margin:.55rem 0}
  .origin-status{font-size:var(--caption-size)}
  .origin-error{display:flex;align-items:center;gap:.45rem;flex-wrap:wrap}
  .reaction-action{display:flex;justify-content:end;margin-block-start:.65rem}
</style>
