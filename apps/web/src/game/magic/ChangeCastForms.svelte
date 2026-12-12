<script lang="ts">
  import { ApiError, errorMessage } from '../../ui/api';
  import { referenceKey } from '../../builder/api';
  import { newCommandId } from '../command';
  import { uncertainHitPointResult } from '../hp-api';
  import FormGearChoices from './FormGearChoices.svelte';
  import { readCastForms, reselectCastForms, type CastEffectOptions, type CastEffectRecipient, type CastForm, type CastFormGear, type CastFormSelection } from './api';

  let {campaignId, castId, options, refresh}: {
    campaignId: string; castId: string; options: CastEffectOptions; refresh: () => void;
  } = $props();
  let picked = $state('');
  let search = $state('');
  let formKey = $state('');
  let gear = $state<CastFormGear>({});
  let seen = $state(false);
  let confirmed = $state(false);
  let forms = $state<CastForm[]>([]);
  let pending = $state<{target: CastEffectRecipient; transformation: CastFormSelection; label: string}[]>([]);
  let busy = $state(false);
  let error = $state('');
  let notice = $state('');

  function key(target: CastEffectRecipient) {
    return 'characterId' in target ? target.characterId : target.participantId;
  }
  const targets = $derived([...options.targets, ...(options.creatures ?? [])].filter(target => target.activeForm?.form
    && (options.formReselection?.rule.targets !== 'caster'
      || 'characterId' in target && target.characterId === options.formReselection.casterId)));
  const target = $derived(targets.length === 1 ? targets[0] : targets.find(candidate => key(candidate) === picked));
  const form = $derived(forms.find(candidate => referenceKey(candidate.form) === formKey));
  const canChoose = $derived(!busy && !!target?.activeForm && !!form && (!options.requiresSeenForm || seen));

  $effect(() => {
    const recipient = target;
    if (!recipient?.activeForm?.form) return;
    const controller = new AbortController();
    const current = referenceKey(recipient.activeForm.form);
    const query = search.trim();
    const timer = setTimeout(() => {
      void readCastForms(campaignId, castId, recipient, query, controller.signal).then(result => {
        if (!controller.signal.aborted) forms = result.forms.filter(candidate => referenceKey(candidate.form) !== current);
      }).catch(cause => {
        if (!controller.signal.aborted) error = errorMessage(cause, 'Impossibile leggere le forme disponibili.');
      });
    }, 180);
    return () => {clearTimeout(timer); controller.abort();};
  });

  function choose() {
    if (!canChoose || !target || !form) return;
    const choice = {target, transformation:{form:form.form, seen, ...gear}, label:form.name};
    pending = [...pending.filter(row => key(row.target) !== key(choice.target)), choice];
    formKey = '';
    gear = {};
    seen = false;
  }

  async function submit() {
    if (busy || !pending.length || !options.formReselection || (!options.formReselection.expectedTurn && !confirmed)) return;
    const commandId = newCommandId();
    const send = () => reselectCastForms(campaignId, castId, options, commandId, confirmed, pending);
    busy = true;
    error = '';
    notice = '';
    try {
      try { await send(); } catch (cause) {
        if (!uncertainHitPointResult(cause)) throw cause;
        await send();
      }
      pending = [];
      confirmed = false;
      notice = 'Cambio di forma registrato.';
      refresh();
    } catch (cause) {
      error = cause instanceof ApiError && cause.detail ? cause.detail : errorMessage(cause, 'Il cambio di forma non è riuscito.');
      if (cause instanceof ApiError && cause.status === 409) {
        pending = [];
        refresh();
      }
    } finally { busy = false; }
  }
</script>

{#if targets.length}
  <section class="form-changes" aria-label="Cambia le forme attive">
    <h4>Cambia forma</h4>
    {#if targets.length > 1}
      <label>Destinatario
        <select bind:value={picked} disabled={busy} onchange={() => {formKey = ''; gear = {}; seen = false; forms = [];}}>
          <option value="">Scegli un destinatario</option>
          {#each targets as row (key(row))}<option value={key(row)}>{row.name}</option>{/each}
        </select>
      </label>
    {:else if target}<p>{target.name}</p>{/if}
    {#if target}
      <label>Cerca nel bestiario <input type="search" maxlength="80" bind:value={search} disabled={busy}
        oninput={() => {formKey = ''; forms = [];}} /></label>
      <label>Forma
        <select bind:value={formKey} disabled={busy || !forms.length}>
          <option value="">Scegli una forma</option>
          {#each forms as candidate (referenceKey(candidate.form))}
            <option value={referenceKey(candidate.form)}>{candidate.name} · GS {candidate.challenge}</option>
          {/each}
        </select>
      </label>
      {#if options.requiresSeenForm}
        <label class="attest"><input type="checkbox" bind:checked={seen} disabled={busy} /> Il lanciatore ha osservato la forma.</label>
      {/if}
      {#if form && options.gearChoices && 'characterId' in target}
        <FormGearChoices {campaignId} characterId={target.characterId} policy={options.gearChoices} {busy}
          bind:selection={gear} />
      {/if}
      <button class="shell-button" type="button" disabled={!canChoose} onclick={choose}>Aggiungi alla scelta</button>
    {/if}
    {#if pending.length}
      <ul>
        {#each pending as choice (key(choice.target))}
          <li>{choice.target.name} · {choice.label}
            <button type="button" class="shell-button" disabled={busy}
              onclick={() => pending = pending.filter(row => key(row.target) !== key(choice.target))}>Rimuovi</button>
          </li>
        {/each}
      </ul>
      {#if !options.formReselection?.expectedTurn}
        <label class="attest"><input type="checkbox" bind:checked={confirmed} disabled={busy} /> Confermo l’azione al tavolo.</label>
      {/if}
      <button type="button" class="shell-button shell-primary" disabled={busy || (!options.formReselection?.expectedTurn && !confirmed)}
        onclick={submit}>Registra il cambio</button>
    {/if}
    {#if notice}<p class="campaign-feedback" role="status">{notice}</p>{/if}
    {#if error}<p class="campaign-problem" role="alert">{error}</p>{/if}
  </section>
{/if}

<style>
  .form-changes{margin:.65rem 0 0;padding:.65rem .75rem;border:1px solid var(--border);border-radius:var(--radius-control);display:grid;gap:.45rem}
  h4{margin:0;font:1.04rem/1.2 var(--heading)}
  p,ul{margin:0}
  label{display:grid;gap:.2rem;font-size:var(--label-size)}
  .attest{display:flex;align-items:center;gap:.45rem}
  button{justify-self:start}
</style>
