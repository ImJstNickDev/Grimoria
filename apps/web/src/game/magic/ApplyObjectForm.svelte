<script lang="ts">
  import { ApiError, errorMessage } from '../../ui/api';
  import { referenceKey } from '../../builder/api';
  import { newCommandId } from '../command';
  import { uncertainHitPointResult } from '../hp-api';
  import { applyObjectCastForm, readObjectCastForms, type CastEffectOptions, type CastForm, type ObjectSize } from './api';

  let {campaignId, castId, options, refresh}: {
    campaignId: string; castId: string; options: CastEffectOptions; refresh: () => void;
  } = $props();
  const sizes: Record<ObjectSize,string> = {tiny:'Minuscola', small:'Piccola', medium:'Media', large:'Grande', huge:'Enorme', gargantuan:'Mastodontica'};
  let size = $state<ObjectSize | ''>('');
  let query = $state('');
  let distance = $state<number | undefined>();
  let selected = $state('');
  let forms = $state<CastForm[]>([]);
  let confirmed = $state(false);
  let busy = $state(false);
  let error = $state('');
  const target = $derived(options.objectForm);
  const chosen = $derived(forms.find(candidate => referenceKey(candidate.form) === selected));

  $effect(() => {
    if (!size || !target?.available) return;
    const controller = new AbortController();
    void readObjectCastForms(campaignId,castId,size,query,controller.signal).then(result => {
      if (!controller.signal.aborted) forms = result.forms;
    }).catch(cause => {
      if (!controller.signal.aborted) error = errorMessage(cause,'Impossibile leggere le forme disponibili.');
    });
    return () => controller.abort();
  });

  function resetForm() { forms = []; selected = ''; }

  async function apply() {
    if (busy || !target?.available || !chosen || !size || distance === undefined || !confirmed) return;
    busy = true;
    error = '';
    const choice = {form:chosen.form,size,distanceFeet:distance};
    const context = options;
    const candidate = target;
    const commandId = newCommandId();
    const send = () => applyObjectCastForm(campaignId,castId,context,candidate,choice,commandId);
    try {
      try { await send(); } catch (cause) {
        if (!uncertainHitPointResult(cause)) throw cause;
        await send();
      }
      refresh();
    } catch (cause) {
      error = errorMessage(cause,'La trasformazione non è stata applicata.');
      if (cause instanceof ApiError && cause.status === 409) refresh();
    } finally { busy = false; }
  }
</script>

{#if target?.available}
  <section aria-label="Trasforma l’oggetto" class="object-form">
    <h4>Forma di {target.name}</h4>
    <label class="shell-field">Taglia dell’oggetto
      <select bind:value={size} disabled={busy} onchange={resetForm}>
        <option value="">Scegli una taglia</option>
        {#each Object.entries(sizes) as [key,label]}<option value={key}>{label}</option>{/each}
      </select>
    </label>
    <label class="shell-field">Distanza in piedi
      <input type="number" min="0" step="1" bind:value={distance} disabled={busy} />
    </label>
    <label class="shell-field">Cerca nel bestiario
      <input type="search" maxlength="80" bind:value={query} disabled={busy || !size} oninput={resetForm} />
    </label>
    <label class="shell-field">Forma
      <select bind:value={selected} disabled={busy || !forms.length}>
        <option value="">Scegli una forma</option>
        {#each forms as candidate (referenceKey(candidate.form))}
          <option value={referenceKey(candidate.form)}>{candidate.name} · GS {candidate.challenge}</option>
        {/each}
      </select>
    </label>
    <label><input type="checkbox" bind:checked={confirmed} disabled={busy} /> L’oggetto è non magico, visibile e libero a terra. La forma ha spazio per apparire.</label>
    <button type="button" class="shell-button shell-primary" disabled={busy || !confirmed || !chosen || !size || distance === undefined || !Number.isInteger(distance) || distance < 0} onclick={apply}>Trasforma oggetto</button>
  </section>
{:else if target?.applied}
  <p role="status">Forma registrata in Combattimento.</p>
{/if}
{#if error}<p class="campaign-problem" role="alert">{error}</p>{/if}

<style>
  .object-form{display:grid;gap:.45rem;margin-top:.65rem;padding:.65rem .75rem;border:1px solid var(--border);border-radius:var(--radius-control)}
  h4{margin:0;font:1.04rem/1.2 var(--heading)}
</style>
