<script lang="ts">
  import { onMount } from 'svelte';
  import type { EffectOperation, ExhaustionCause, ExhaustionExposure, ExhaustionSource, RuntimeEffect } from '../effects-api';
  import { exhaustionCauseKeys, exhaustionCauseLabels, exhaustionExposureLabels } from './effect-model';

  let {kind, effect, sources, busy, problem, onapply, oncancel}: {
    kind: 'recordExhaustionCause' | 'resolveExhaustionCause';
    effect?: RuntimeEffect; sources: ExhaustionSource[]; busy: boolean; problem?: string;
    onapply: (operation: EffectOperation) => void; oncancel: () => void;
  } = $props();

  type Edition = ExhaustionSource['edition'];
  const exposures: {id: ExhaustionExposure; circumstance: string; edition?: Edition; dc?: number}[] = [
    {id: 'dehydration', circumstance: 'Il personaggio ha bevuto meno di metà dell’acqua richiesta.'},
    {id: 'halfWater', edition: '2014', dc: 15,
      circumstance: 'Registra il tiro salvezza fisico di Costituzione, CD 15.'},
    {id: 'malnutrition', circumstance: 'Il tavolo ha verificato il tempo trascorso con cibo insufficiente.'},
    {id: 'limitedFood', edition: '2024', dc: 10,
      circumstance: 'Registra il tiro salvezza fisico di Costituzione, CD 10.'},
    {id: 'suffocation', edition: '2024',
      circumstance: 'Il turno è terminato dopo che il personaggio ha esaurito il fiato.'},
  ];
  let sourceIndex = $state('');
  let chosen = $state<ExhaustionExposure | ''>('');
  let cause = $state<ExhaustionCause | ''>('');
  let total = $state<number | undefined>();
  let heading: HTMLHeadingElement;
  const source = $derived(sources.length === 1 ? sources[0] : sourceIndex ? sources[Number(sourceIndex)] : undefined);
  const edition = $derived(effect?.edition ?? source?.edition);
  const exposureRows = $derived(edition ? exposures.filter(row => row.edition == null || row.edition === edition) : []);
  const exposure = $derived(exposureRows.find(row => row.id === chosen));
  const resolveRows = $derived(exhaustionCauseKeys.filter(key => {
    const row = effect?.exhaustionCauses?.[key];
    return !!row?.levels && row.locked;
  }));
  const resolvedCause = $derived(cause || (resolveRows.length === 1 ? resolveRows[0] : ''));
  const ready = $derived(kind === 'resolveExhaustionCause'
    ? Boolean(effect && resolvedCause)
    : Boolean((effect || source) && exposure && (exposure.dc == null || Number.isInteger(total))));

  onMount(() => heading.focus({preventScroll:true}));

  function submit(event: SubmitEvent) {
    event.preventDefault();
    if (busy || !ready) return;
    if (kind === 'resolveExhaustionCause' && effect && resolvedCause) {
      onapply({kind, effectId:effect.id, cause:resolvedCause});
    } else if (kind === 'recordExhaustionCause' && exposure) {
      onapply({kind, effectId:effect?.id, reference:effect ? undefined : source?.reference,
        exposure:exposure.id, total:exposure.dc == null ? undefined : total});
    }
  }
</script>

<form class="cause-editor" onsubmit={submit}>
  <h3 tabindex="-1" bind:this={heading}>{kind === 'recordExhaustionCause' ? 'Registra causa di Esaurimento' : 'Risolvi causa di Esaurimento'}</h3>
  {#if kind === 'recordExhaustionCause'}
    {#if !effect && sources.length > 1}
      <label class="shell-field">Regola di Esaurimento
        <select aria-label="Regola di Esaurimento" bind:value={sourceIndex} required disabled={busy}
          onchange={() => { chosen = ''; total = undefined; }}>
          <option value="">Scegli una fonte</option>
          {#each sources as row, index (index)}<option value={String(index)}>{row.title} · {row.edition}</option>{/each}
        </select>
      </label>
    {:else if edition}
      <p class="campaign-muted">Regola {edition}</p>
    {/if}
    {#if edition}
      <label class="shell-field">Circostanza
        <select aria-label="Circostanza di Esaurimento" bind:value={chosen} required disabled={busy}
          onchange={() => total = undefined}>
          <option value="">Scegli una circostanza</option>
          {#each exposureRows as row (row.id)}<option value={row.id}>{exhaustionExposureLabels[row.id]}</option>{/each}
        </select>
      </label>
    {/if}
    {#if exposure}
      <p>{exposure.circumstance}</p>
      {#if exposure.dc != null}
        <label class="shell-field">Totale del tiro fisico
          <input type="number" step="1" inputmode="numeric" bind:value={total} required disabled={busy} />
        </label>
      {/if}
    {/if}
  {:else}
    {#if resolveRows.length > 1}
      <label class="shell-field">Causa risolta
        <select aria-label="Causa risolta" bind:value={cause} required disabled={busy}>
          <option value="">Scegli una causa</option>
          {#each resolveRows as item (item)}<option value={item}>{exhaustionCauseLabels[item]}</option>{/each}
        </select>
      </label>
    {:else if resolvedCause}
      <p><strong>{exhaustionCauseLabels[resolvedCause]}</strong></p>
    {/if}
    {#if resolvedCause}
      {#if resolvedCause === 'suffocation'}
        <p>Conferma che il personaggio ha ripreso a respirare. Verranno rimossi i livelli di soffocamento.</p>
      {:else if edition === '2014'}
        <p>Conferma il recupero del cibo e dell’acqua richiesti. Il riposo potrà rimuovere i livelli dovuti alla privazione.</p>
      {:else}
        <p>Conferma che il personaggio ha assunto la quantità necessaria di {resolvedCause === 'dehydration' ? 'acqua' : 'cibo'}.</p>
      {/if}
    {/if}
  {/if}
  {#if problem}<p class="campaign-problem" role="alert">{problem}</p>{/if}
  <div class="actions">
    <button type="button" class="shell-button" disabled={busy} onclick={oncancel}>Annulla</button>
    <button type="submit" class="shell-button shell-primary" disabled={busy || !ready}>
      {kind === 'recordExhaustionCause' ? 'Conferma circostanza' : 'Conferma risoluzione'}
    </button>
  </div>
</form>

<style>
  .cause-editor{display:grid;gap:.65rem;padding-block-start:.4rem}
  h3{margin:0;font:1.24rem/1.2 var(--heading)}
  p{margin:0;font-size:var(--label-size)}
  .actions{display:flex;flex-wrap:wrap;gap:.45rem;justify-content:end;margin-top:.35rem}
</style>
