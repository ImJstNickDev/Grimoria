<script lang="ts">
  import { ApiError, errorMessage } from '../../ui/api';
  import { newCommandId } from '../command';
  import { uncertainHitPointResult } from '../hp-api';
  import { referenceKey } from '../../builder/api';
  import { reductionTargets } from '../runtime/effect-model';
  import ChangeCastForms from './ChangeCastForms.svelte';
  import FormGearChoices from './FormGearChoices.svelte';
  import ApplyObjectForm from './ApplyObjectForm.svelte';
  import type { CastFormGear, CreatureObjectSelection, ObjectSize } from './api';
  import { applyCastEffect, readCastEffectOptions, readCastForms, type CastEffectOptions, type CastEffectRecipient, type CastForm } from './api';

  let {campaignId, castId, revision}: {campaignId: string; castId: string; revision: number} = $props();
  let view = $state<CastEffectOptions | null>(null);
  let picked = $state('');
  let outcomeFor = $state('');
  let wholeTargetInside = $state(false);
  let willingFor = $state('');
  let eligible = $state(false);
  let seen = $state(false);
  let temporaryChoice = $state<'keep' | 'replace' | ''>('');
  let query = $state('');
  let forms = $state<CastForm[]>([]);
  let formKey = $state('');
  let objectMode = $state(false);
  let objectName = $state('');
  let objectSize = $state<ObjectSize | ''>('');
  let targetSize = $state<ObjectSize | ''>('');
  let objectArmorClass = $state<number>();
  let objectHitPoints = $state<number>();
  let distanceFeet = $state<number>();
  let visibleTarget = $state(false);
  let wholeObject = $state(false);
  const sizes: Record<ObjectSize,string> = {
    tiny: 'Minuscola', small: 'Piccola', medium: 'Media', large: 'Grande',
    huge: 'Enorme', gargantuan: 'Mastodontica',
  };

  let gear = $state<CastFormGear>({});
  let targetTouched = $state(false);
  let remedyKind = $state<'curse' | 'reduction' | ''>('');
  let reductionId = $state('');
  let equivalenceNote = $state('');
  let busy = $state(false);
  let error = $state('');
  let notice = $state('');
  let reload = $state(0);
  const targets = $derived([...(view?.targets ?? []), ...(view?.creatures ?? [])]);
  const remaining = $derived(targets.filter(target => !target.applied && !target.antimagicProtected));
  const protectedTargets = $derived(targets.filter(target => !target.applied && target.antimagicProtected));
  const target = $derived(remaining.length === 1 ? remaining[0] : remaining.find(row => recipientId(row) === picked));
  const consentKey = $derived(target ? `${castId}/${recipientId(target)}` : '');
  const willing = $derived(consentKey !== '' && willingFor === consentKey);
  const form = $derived(forms.find(row => referenceKey(row.form) === formKey));
  const chooseRemedy = $derived(view?.restoresReduction && view.requiresCurseTargetTouched);
  const removesCurse = $derived(view?.requiresCurseTargetTouched && (!chooseRemedy || remedyKind === 'curse'));
  const restoresReduction = $derived(view?.restoresReduction && (!chooseRemedy || remedyKind === 'reduction'));
  const reductions = $derived(target && 'characterId' in target ? view?.restorableReductions?.[target.characterId] ?? [] : []);
  const reduction = $derived(reductions.find(row => row.effectId === reductionId));
  const requiredOutcome = $derived(objectMode ? 'failedSave' : view?.requiredOutcome);
  const permitsWilling = $derived(objectMode || view?.permitsWilling === true);
  const creatureToObject = $derived.by((): CreatureObjectSelection | undefined => {
    const rule = view?.creatureToObject;
    if (!objectMode || !rule || !objectName.trim() || !objectSize || !targetSize ||
        !within(objectArmorClass, 1, 99) || !within(objectHitPoints, 1, 99999) ||
        !within(distanceFeet, 0, rule.rangeFeet) || !visibleTarget || !wholeObject ||
        rule.excludesShapechangers && !eligible) return;
    if (Object.keys(sizes).indexOf(objectSize) > Object.keys(sizes).indexOf(targetSize)) return;
    return {
      object: {name: objectName.trim(), size: objectSize, armorClass: objectArmorClass, hitPoints: objectHitPoints},
      targetSize, distanceFeet, visibleTarget, nonmagicalWholeObject: wholeObject,
      targetIsShapechanger: rule.excludesShapechangers ? false : undefined,
    };
  });

  function within(value: number | undefined, min: number, max: number): value is number {
    return value !== undefined && Number.isInteger(value) && value >= min && value <= max;
  }
  const ready = $derived(!busy && !!target
    && (!chooseRemedy || !!remedyKind)
    && (!(removesCurse || restoresReduction) || targetTouched)
    && (!restoresReduction || (!!reduction && (!reduction.attestEquivalent || !!equivalenceNote.trim())))
    && (requiredOutcome === 'willing' ? willing : !requiredOutcome || outcomeFor === recipientId(target) || (permitsWilling && willing))
    && (objectMode ? !!creatureToObject : (!view?.requiresForm || (!!form && (!view.requiresShapechangerAttestation || eligible)
      && (!view.requiresSeenForm || seen)
      && (!view.offersTemporaryChoice || !!temporaryChoice)))));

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
    if (!view?.requiresForm || !target || objectMode) return;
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
    targetTouched = false;
    remedyKind = '';
    reductionId = '';
    equivalenceNote = '';
    wholeTargetInside = false;
    outcomeFor = '';
    willingFor = '';
    eligible = false;
    seen = false;
    temporaryChoice = '';
    query = '';
    formKey = '';
    objectName = '';
    objectSize = '';
    targetSize = '';
    objectArmorClass = undefined;
    objectHitPoints = undefined;
    distanceFeet = undefined;
    visibleTarget = false;
    wholeObject = false;
    gear = {};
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
    const outcome = permitsWilling && willing ? 'willing' : requiredOutcome ?? undefined;
    const transformation = !objectMode && context.requiresForm && form ? {
      form: form.form,
      ...gear,
      temporaryChoice: temporaryChoice || undefined,
      targetIsShapechanger: context.requiresShapechangerAttestation ? false as const : undefined,
      seen: context.requiresSeenForm ? seen : undefined,
    } : undefined;
    const touched = removesCurse ? targetTouched : undefined;
    const restoration = restoresReduction && reduction ? {effectId: reduction.effectId, targetTouched,
      equivalenceNote: reduction.attestEquivalent ? equivalenceNote.trim() : undefined} : undefined;
    const object = creatureToObject;
    const send = () => applyCastEffect(campaignId, castId, context, recipient, commandId, attested, outcome, transformation, touched, restoration, object);
    try {
      try { await send(); } catch (cause) {
        if (!uncertainHitPointResult(cause)) throw cause;
        await send();
      }
      notice = restoration ? `Riduzione rimossa da ${recipient.name}.`
        : touched ? `Rimozione della maledizione registrata per ${recipient.name}.` : `Effetto applicato a ${recipient.name}.`;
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

{#if view?.available && view.objectForm}
  <ApplyObjectForm {campaignId} {castId} options={view} refresh={() => reload += 1} />
{/if}
{#if view?.available && (remaining.length || protectedTargets.length)}
  <section class="effect-application" aria-label="Applica l’effetto dell’incantesimo">
    <h4>Effetto dell’incantesimo</h4>
    {#if protectedTargets.length}
      <ul class="protected-targets" aria-label="Destinatari protetti">
        {#each protectedTargets as row (recipientId(row))}
          <li>{row.name} · Protetto dall’antimagia al rilascio del lancio</li>
        {/each}
      </ul>
    {/if}
    {#if remaining.length}<div class="apply-row">
      {#if remaining.length > 1}
        <label>Destinatario
          <select aria-label="Destinatario dell’effetto" value={target ? recipientId(target) : ''} disabled={busy}
            onchange={event => { picked = event.currentTarget.value; resetChoice(); }}>
            <option value="">Scegli un destinatario</option>
            {#each remaining as row (recipientId(row))}<option value={recipientId(row)}>{row.name}</option>{/each}
          </select>
        </label>
      {:else if target}<p>Destinatario · {target.name}</p>{/if}
      {#if view.creatureToObject && target}
        <label>Tipo di forma
          <select value={objectMode ? 'object' : 'creature'} disabled={busy}
            onchange={event => { resetChoice(); objectMode = event.currentTarget.value === 'object'; }}>
            <option value="creature">Creatura</option>
            <option value="object">Oggetto</option>
          </select>
        </label>
      {/if}
      {#if requiredOutcome && requiredOutcome !== 'willing' && target}
        <label class="attest"><input type="checkbox" checked={outcomeFor === recipientId(target)} disabled={busy || willing}
          onchange={event => outcomeFor = event.currentTarget.checked && target ? recipientId(target) : ''} />
          {requiredOutcome === 'attackHit' ? 'Il bersaglio è stato colpito.' : 'Il bersaglio ha fallito il tiro salvezza.'}
        </label>
      {/if}
      {#if permitsWilling && target}
        <label class="attest"><input type="checkbox" checked={willing} disabled={busy}
          onchange={event => willingFor = event.currentTarget.checked ? consentKey : ''} /> Il bersaglio è consenziente.</label>
      {/if}
      {#if view.requiresWholeTargetInside && target}
        <label class="attest"><input type="checkbox" bind:checked={wholeTargetInside} disabled={busy} /> Il bersaglio è interamente nell’area.</label>
      {/if}
      {#if objectMode && target && view.creatureToObject}
        <label>Nome dell’oggetto <input bind:value={objectName} maxlength="160" disabled={busy} /></label>
        <label>Taglia del bersaglio
          <select bind:value={targetSize} disabled={busy}>
            <option value="">Scegli una taglia</option>
            {#each Object.entries(sizes) as [size, label]}<option value={size}>{label}</option>{/each}
          </select>
        </label>
        <label>Taglia dell’oggetto
          <select bind:value={objectSize} disabled={busy}>
            <option value="">Scegli una taglia</option>
            {#each Object.entries(sizes) as [size, label]}<option value={size}>{label}</option>{/each}
          </select>
        </label>
        <label>CA dell’oggetto <input type="number" step="1" min="1" max="99" bind:value={objectArmorClass} disabled={busy} /></label>
        <label>PF dell’oggetto <input type="number" step="1" min="1" max="99999" bind:value={objectHitPoints} disabled={busy} /></label>
        <label>Distanza in piedi <input type="number" step="1" min="0" max={view.creatureToObject.rangeFeet} bind:value={distanceFeet} disabled={busy} /></label>
        <label class="attest"><input type="checkbox" bind:checked={visibleTarget} disabled={busy} /> Il lanciatore vede il bersaglio.</label>
        <label class="attest"><input type="checkbox" bind:checked={wholeObject} disabled={busy} /> La forma è un oggetto intero e non magico.</label>
        {#if view.creatureToObject.excludesShapechangers}
          <label class="attest"><input type="checkbox" bind:checked={eligible} disabled={busy} /> Il bersaglio non è un mutaforma.</label>
        {/if}
      {:else if view.requiresForm && target}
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
        {#if view.requiresSeenForm}
          <label class="attest"><input type="checkbox" bind:checked={seen} disabled={busy} /> Il lanciatore ha osservato la forma.</label>
        {/if}
        {#if form && view.gearChoices && 'characterId' in target}
          <FormGearChoices {campaignId} characterId={target.characterId} policy={view.gearChoices} {busy}
            bind:selection={gear} />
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
      {#if chooseRemedy && target}
        <label>Rimedio
          <select bind:value={remedyKind} disabled={busy}>
            <option value="">Scegli un rimedio</option>
            <option value="curse">Rimuovi maledizioni</option>
            <option value="reduction" disabled={!reductions.length}>Ripristina una riduzione</option>
          </select>
        </label>
      {/if}
      {#if restoresReduction && target}
        <label>Riduzione da ripristinare
          <select bind:value={reductionId} disabled={busy} onchange={() => equivalenceNote = ''}>
            <option value="">Scegli una riduzione</option>
            {#each reductions as row (row.effectId)}
              <option value={row.effectId}>{row.name} · {reductionTargets[row.stat]} −{row.amount}</option>
            {/each}
          </select>
        </label>
        {#if reduction?.attestEquivalent}
          <label>Motivo per cui il rimedio è equivalente
            <input maxlength="240" bind:value={equivalenceNote} disabled={busy} />
          </label>
        {/if}
      {/if}
      {#if (removesCurse || restoresReduction) && target}
        <label class="attest"><input type="checkbox" bind:checked={targetTouched} disabled={busy} /> Il lanciatore ha toccato il personaggio.</label>
      {/if}
      <button type="button" class="shell-button shell-primary" disabled={!ready} onclick={apply}>{restoresReduction ? 'Ripristina la riduzione' : removesCurse ? 'Rimuovi maledizioni' : 'Applica effetto'}</button>
    </div>{/if}
  </section>
{/if}
{#if view?.available && view.formReselection}
  <ChangeCastForms {campaignId} {castId} options={view} refresh={() => reload += 1} />
{/if}
{#if notice}<p class="campaign-feedback" role="status">{notice}</p>{/if}
{#if error}<p class="campaign-problem" role="alert">{error}</p>{/if}

<style>
  .effect-application{margin:.65rem 0 0;padding:.65rem .75rem;border:1px solid var(--border);border-radius:var(--radius-control)}
  h4{margin:0 0 .4rem;font:1.04rem/1.2 var(--heading)}
  p{margin:0;color:var(--muted)}
  .apply-row{display:flex;flex-wrap:wrap;gap:.45rem;align-items:end;justify-content:space-between}
  .protected-targets{margin:.35rem 0;padding-inline-start:1.15rem;color:var(--muted);font-size:var(--label-size)}
  label{display:grid;min-width:0;gap:.2rem;font-size:var(--label-size);flex:1 1 11rem}
  .attest{display:flex;align-items:center;gap:.45rem;flex-basis:100%}
  select{width:100%;min-width:0}
  .campaign-feedback,.campaign-problem{margin:.56rem 0 0}
</style>
