<script lang="ts">
  import { ApiError, errorMessage } from '../../ui/api';
  import { newCommandId } from '../command';
  import { uncertainHitPointResult } from '../hp-api';
  import { applyCastEffect, readCastEffectOptions, type CastEffectOptions, type CastEffectRecipient } from './api';

  let {campaignId, castId, revision}: {campaignId: string; castId: string; revision: number} = $props();
  let view = $state<CastEffectOptions | null>(null);
  let picked = $state('');
  let outcomeFor = $state('');
  let wholeTargetInside = $state(false);
  let busy = $state(false);
  let error = $state('');
  let notice = $state('');
  let reload = $state(0);
  const remaining = $derived([...(view?.targets ?? []), ...(view?.creatures ?? [])].filter(target => !target.applied));
  const target = $derived(remaining.length === 1 ? remaining[0] : remaining.find(row => recipientId(row) === picked));

  function recipientId(target: CastEffectRecipient) {
    return 'characterId' in target ? target.characterId : `${target.encounterId}/${target.participantId}`;
  }

  $effect(() => {
    const campaign = campaignId;
    const cast = castId;
    void revision; void reload;
    const ctl = new AbortController();
    void readCastEffectOptions(campaign, cast, ctl.signal).then(result => {
      if (!ctl.signal.aborted) view = result;
    }).catch(cause => {
      if (!ctl.signal.aborted) {
        view = null;
        if (!(cause instanceof ApiError && [401, 403, 404].includes(cause.status))) {
          error = errorMessage(cause, 'Impossibile leggere i destinatari disponibili.');
        }
      }
    });
    return () => ctl.abort();
  });

  async function apply() {
    const context = view;
    const recipient = target;
    if (busy || !context?.available || !recipient || (context.requiredOutcome && outcomeFor !== recipientId(recipient))) return;
    busy = true;
    error = '';
    notice = '';
    const commandId = newCommandId();
    const attested = context.requiresWholeTargetInside ? wholeTargetInside : undefined;
    const send = () => applyCastEffect(campaignId, castId, context, recipient, commandId, attested, context.requiredOutcome ?? undefined);
    try {
      try { await send(); } catch (cause) {
        if (!uncertainHitPointResult(cause)) throw cause;
        await send();
      }
      notice = `Effetto applicato a ${recipient.name}.`;
      const match = recipientId(recipient);
      view = {...context,
        targets:context.targets.map(row => recipientId(row) === match ? {...row, applied:true} : row),
        creatures:context.creatures?.map(row => recipientId(row) === match ? {...row, applied:true} : row),
      };
      outcomeFor = '';
      wholeTargetInside = false;
      reload += 1;
    } catch (cause) {
      error = cause instanceof ApiError && cause.detail ? cause.detail : errorMessage(cause, 'L’effetto non è stato applicato.');
      if (cause instanceof ApiError && cause.status === 409) reload += 1;
    } finally {
      busy = false;
    }
  }
</script>

{#if view?.available && remaining.length}
  <section class="effect-application" aria-label="Applica l’effetto dell’incantesimo">
    <h4>Effetto dell’incantesimo</h4>
    <div class="apply-row">
      {#if remaining.length > 1}
        <label>Destinatario
          <select aria-label="Destinatario dell’effetto" value={target ? recipientId(target) : ''} disabled={busy}
            onchange={event => { picked = event.currentTarget.value; wholeTargetInside = false; outcomeFor = ''; }}>
            <option value="">Scegli un destinatario</option>
            {#each remaining as row (recipientId(row))}<option value={recipientId(row)}>{row.name}</option>{/each}
          </select>
        </label>
      {:else if target}<p>Destinatario · {target.name}</p>{/if}
      {#if view.requiredOutcome && target}
        <label class="attest"><input type="checkbox" checked={outcomeFor === recipientId(target)} disabled={busy}
          onchange={event => outcomeFor = event.currentTarget.checked && target ? recipientId(target) : ''} />
          {view.requiredOutcome === 'attackHit' ? 'Il bersaglio è stato colpito.' : 'Il bersaglio ha fallito il tiro salvezza.'}
        </label>
      {/if}
      {#if view.requiresWholeTargetInside && target}
        <label class="attest"><input type="checkbox" bind:checked={wholeTargetInside} disabled={busy} /> Il bersaglio è interamente nell’area.</label>
      {/if}
      <button type="button" class="shell-button shell-primary" disabled={busy || !target || (!!view.requiredOutcome && outcomeFor !== recipientId(target))} onclick={apply}>Applica effetto</button>
    </div>
  </section>
{/if}
{#if notice}<p class="campaign-feedback" role="status">{notice}</p>{/if}
{#if error}<p class="campaign-problem" role="alert">{error}</p>{/if}

<style>
  .effect-application{margin:.65rem 0 0;padding:.65rem .75rem;border:1px solid var(--border);border-radius:var(--radius-control)}
  h4{margin:0 0 .4rem;font:1.04rem/1.2 var(--heading)}
  p{margin:0;color:var(--muted)}
  .apply-row{display:flex;flex-wrap:wrap;gap:.45rem;align-items:end;justify-content:space-between}
  label{display:grid;min-width:0;gap:.2rem;font-size:var(--label-size);flex:1 1 11rem}
  .attest{display:flex;align-items:center;gap:.45rem;flex-basis:100%}
  select{width:100%;min-width:0}
  .campaign-feedback,.campaign-problem{margin:.56rem 0 0}
</style>
