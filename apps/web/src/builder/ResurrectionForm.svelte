<script lang="ts">
  import { tick } from 'svelte';
  import { newCommandId } from '../game/command';
  import { readHitPoints, recordResurrection, staleHitPoints, uncertainHitPointResult } from '../game/hp-api';
  import type { Resurrection } from '../game/hp-api';
  import { hpInteger } from '../game/hp-model';
  import type { HitPointView } from '../game/hp-model';
  import { ApiError, errorMessage } from '../ui/api';

  let {campaignId, characterId, onUpdate}: {campaignId: string; characterId: string; onUpdate: () => void} = $props();
  const maximumHint = $props.id();
  let opened = $state(false);
  let beginning = $state<HTMLButtonElement>();
  let amountField = $state<HTMLInputElement>();
  let view = $state<HitPointView | null>(null);
  let loading = $state(false);
  let saving = $state(false);
  let problem = $state('');
  let amount = $state<number | undefined>();
  let circumstance = $state('');
  let attempt = $state<{context: HitPointView; result: Resurrection; commandId: string} | null>(null);
  const capacity = $derived(view?.resurrection);
  const canResurrect = $derived(Boolean(capacity && !capacity.blockedByExhaustion));
  const valid = $derived(canResurrect && !!capacity && hpInteger(amount, 1) && amount <= capacity.maximum && !!circumstance.trim());

  $effect(() => {
    if (!opened) return;
    const controller = new AbortController();
    loading = true;
    problem = '';
    readHitPoints(campaignId, characterId, controller.signal).then(result => {
      if (controller.signal.aborted) return;
      view = result;
      loading = false;
      if (!result.resurrection) problem = 'La resurrezione non è più disponibile per questa scheda.';
      void tick().then(() => amountField?.focus());
    }).catch(error => {
      if (controller.signal.aborted) return;
      loading = false;
      problem = errorMessage(error, 'Impossibile caricare i PF di ritorno.');
    });
    return () => controller.abort();
  });

  async function close() {
    opened = false;
    view = null;
    attempt = null;
    await tick();
    beginning?.focus();
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    if (saving || !view || !capacity || !valid || amount === undefined) return;
    const result = {hitPoints: amount, circumstance: circumstance.trim()};
    attempt ??= {context: view, result, commandId: newCommandId()};
    saving = true;
    problem = '';
    try {
      await recordResurrection(campaignId, characterId, attempt.context, attempt.result, attempt.commandId);
      await close();
      onUpdate();
    } catch (error) {
      if (!uncertainHitPointResult(error)) attempt = null;
      if (staleHitPoints(error) && error instanceof ApiError && error.code !== 'conflict') {
        view = null;
      }
      problem = error instanceof ApiError && [400, 409].includes(error.status) && error.detail
        ? error.detail : errorMessage(error, 'Impossibile registrare la resurrezione.');
    } finally {
      saving = false;
    }
  }
</script>

{#if opened}
  <form class="dm-editor" onsubmit={save} data-pwa-update-blocked={saving || attempt ? '' : undefined}>
    {#if loading}<p class="campaign-muted" role="status">Caricamento dei PF di ritorno…</p>{/if}
    {#if capacity?.blockedByExhaustion}
      <p class="campaign-muted" role="status">Attesta in Effetti la risoluzione di una causa che sospende il recupero dall’Esaurimento.</p>
    {:else if capacity}
      <label class="shell-field">PF di ritorno
        <input bind:this={amountField} type="number" min="1" max={capacity.maximum} step="1" required
          aria-describedby={maximumHint} bind:value={amount} disabled={saving || !!attempt} />
      </label>
      <small id={maximumHint} class="campaign-muted">Massimo al ritorno · {capacity.maximum} PF</small>
      {#if capacity.exhaustionLevelAfter != null}
        <p class="campaign-muted">Esaurimento al ritorno ·
          {capacity.exhaustionLevelAfter === 0 ? 'Rimosso' : `Livello ${capacity.exhaustionLevelAfter}`}</p>
      {/if}
      <label class="shell-field">Circostanza della resurrezione
        <textarea bind:value={circumstance} maxlength="400" required disabled={saving || !!attempt}></textarea>
      </label>
    {/if}
    {#if problem}<p class="campaign-problem" role="alert">{problem}</p>{/if}
    <div class="campaign-actions">
      <button type="button" disabled={saving} onclick={close}>Annulla</button>
      {#if canResurrect}
        <button type="submit" class="campaign-primary" disabled={saving || !valid}>
          {attempt && !saving ? 'Riprova la registrazione' : 'Conferma resurrezione'}
        </button>
      {/if}
    </div>
  </form>
{:else}
  <div class="campaign-actions">
    <button type="button" bind:this={beginning} onclick={() => {opened = true;}}>Registra resurrezione</button>
  </div>
{/if}
