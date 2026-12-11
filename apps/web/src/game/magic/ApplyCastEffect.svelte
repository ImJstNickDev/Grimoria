<script lang="ts">
  import { ApiError, errorMessage } from '../../ui/api';
  import { newCommandId } from '../command';
  import { uncertainHitPointResult } from '../hp-api';
  import { referenceKey } from '../../builder/api';
  import { applyCastEffect, readCastEffectOptions, readCastForms, type CastEffectOptions, type CastEffectRecipient, type CastForm } from './api';

  let {campaignId, castId, revision}: {campaignId: string; castId: string; revision: number} = $props();
  let view = $state<CastEffectOptions | null>(null);
  let picked = $state('');
  let outcomeFor = $state('');
  let wholeTargetInside = $state(false);
  let willing = $state(false);
  let eligible = $state(false);
  let temporaryChoice = $state<'keep' | 'replace' | ''>('');
  let query = $state('');
  let forms = $state<CastForm[]>([]);
  let formKey = $state('');
  let curseTargetTouched = $state(false);
  let busy = $state(false);
  let error = $state('');
  let notice = $state('');
  let reload = $state(0);
  const remaining = $derived([...(view?.targets ?? []), ...(view?.creatures ?? [])].filter(target => !target.applied));
  const target = $derived(remaining.length === 1 ? remaining[0] : remaining.find(row => recipientId(row) === picked));
  const form = $derived(forms.find(row => referenceKey(row.form) === formKey));
  const ready = $derived(!busy && !!target
    && (!view?.requiresCurseTargetTouched || curseTargetTouched)
    && (!view?.requiredOutcome || outcomeFor === recipientId(target) || (view.permitsWilling && willing))
    && (!view?.requiresForm || (!!form && (!view.requiresShapechangerAttestation || eligible)
      && (!view.offersTemporaryChoice || !!temporaryChoice))));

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

  $effect(() => {
    if (!view?.requiresForm || !target) return;
    const campaign = campaignId;
    const cast = castId;
    const recipient = target;
    const search = query.trim();
    const ctl = new AbortController();
    const timer = setTimeout(() => {
      void readCastForms(campaign, cast, recipient, search, ctl.signal).then(result => {
        if (!ctl.signal.aborted) forms = result.forms;
      }).catch(cause => {
        if (!ctl.signal.aborted) error = errorMessage(cause, 'Impossibile leggere le forme disponibili.');
      });
    }, 180);
    return () => { clearTimeout(timer); ctl.abort(); };
  });

  function resetChoice() {
    curseTargetTouched = false;
    wholeTargetInside = false;
    outcomeFor = '';
    willing = false;
    eligible = false;
    temporaryChoice = '';
    query = '';
    formKey = '';
    forms = [];
  }

  async function apply() {
    const context = view;
    const recipient = target;
    if (!ready || !context?.available || !recipient) return;
    busy = true;
    error = '';
    notice = '';
    const commandId = newCommandId();
    const attested = context.requiresWholeTargetInside ? wholeTargetInside : undefined;
    const outcome = context.permitsWilling && willing ? 'willing' : context.requiredOutcome ?? undefined;
    const transformation = context.requiresForm && form ? {
      form: form.form,
      temporaryChoice: temporaryChoice || undefined,
      targetIsShapechanger: context.requiresShapechangerAttestation ? false as const : undefined,
    } : undefined;
    const touched = context.requiresCurseTargetTouched ? curseTargetTouched : undefined;
    const send = () => applyCastEffect(campaignId, castId, context, recipient, commandId, attested, outcome, transformation, touched);
    try {
      try { await send(); } catch (cause) {
        if (!uncertainHitPointResult(cause)) throw cause;
        await send();
      }
      notice = context.requiresCurseTargetTouched ? `Rimozione della maledizione registrata per ${recipient.name}.` : `Effetto applicato a ${recipient.name}.`;
      const match = recipientId(recipient);
      view = {...context,
        targets:context.targets.map(row => recipientId(row) === match ? {...row, applied:true} : row),
        creatures:context.creatures?.map(row => recipientId(row) === match ? {...row, applied:true} : row),
      };
      resetChoice();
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
            onchange={event => { picked = event.currentTarget.value; resetChoice(); }}>
            <option value="">Scegli un destinatario</option>
            {#each remaining as row (recipientId(row))}<option value={recipientId(row)}>{row.name}</option>{/each}
          </select>
        </label>
      {:else if target}<p>Destinatario · {target.name}</p>{/if}
      {#if view.requiredOutcome && target}
        <label class="attest"><input type="checkbox" checked={outcomeFor === recipientId(target)} disabled={busy || willing}
          onchange={event => outcomeFor = event.currentTarget.checked && target ? recipientId(target) : ''} />
          {view.requiredOutcome === 'attackHit' ? 'Il bersaglio è stato colpito.' : 'Il bersaglio ha fallito il tiro salvezza.'}
        </label>
      {/if}
      {#if view.permitsWilling && target}
        <label class="attest"><input type="checkbox" bind:checked={willing} disabled={busy} /> Il bersaglio è consenziente.</label>
      {/if}
      {#if view.requiresWholeTargetInside && target}
        <label class="attest"><input type="checkbox" bind:checked={wholeTargetInside} disabled={busy} /> Il bersaglio è interamente nell’area.</label>
      {/if}
      {#if view.requiresForm && target}
        <label>Cerca nel bestiario
          <input type="search" maxlength="80" bind:value={query} disabled={busy}
            oninput={() => { formKey = ''; forms = []; }} />
        </label>
        <label>Forma
          <select bind:value={formKey} disabled={busy || !forms.length}>
            <option value="">Scegli una forma</option>
            {#each forms as candidate (referenceKey(candidate.form))}
              <option value={referenceKey(candidate.form)}>{candidate.name} · GS {candidate.challenge}</option>
            {/each}
          </select>
        </label>
        {#if view.requiresShapechangerAttestation}
          <label class="attest"><input type="checkbox" bind:checked={eligible} disabled={busy} /> Il bersaglio è idoneo rispetto al requisito del mutaforma.</label>
        {/if}
        {#if view.offersTemporaryChoice}
          <label>Punti ferita temporanei
            <select bind:value={temporaryChoice} disabled={busy}>
              <option value="">Scegli la riserva</option>
              <option value="keep">Conserva i PF temporanei già presenti</option>
              <option value="replace">Usa i PF temporanei della forma</option>
            </select>
          </label>
        {/if}
      {/if}
      {#if view.requiresCurseTargetTouched && target}
        <label class="attest"><input type="checkbox" bind:checked={curseTargetTouched} disabled={busy} /> Il lanciatore ha toccato il personaggio.</label>
      {/if}
      <button type="button" class="shell-button shell-primary" disabled={!ready} onclick={apply}>{view.requiresCurseTargetTouched ? 'Rimuovi maledizioni' : 'Applica effetto'}</button>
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
