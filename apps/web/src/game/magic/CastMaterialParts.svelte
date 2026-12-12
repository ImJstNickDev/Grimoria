<script lang="ts">
  import { formatCoins } from '../../catalog/money';
  import type { CastMaterial, MaterialBreakdown, MaterialPart, MaterialPartSelection } from './api';

  let {parts, items, selected, breakdown, recipients, onchange, createdPart}: {
    parts: MaterialPart[]; items: CastMaterial[][]; selected: MaterialPartSelection[];
    breakdown: MaterialBreakdown[]; recipients: number; onchange: (part: MaterialPartSelection) => void; createdPart?: number;
  } = $props();
</script>

<section class="materials" aria-label="Componenti del lancio">
  <h5>{recipients > 1 ? `Componenti per ${recipients} destinatari` : 'Componenti da fornire'}</h5>
  {#each parts as part, index (index)}
    {@const choice = selected.find(row => row.index === index)}
    {@const options = items[index] ?? []}
    {@const item = options.find(row => row.id === choice?.itemId)}
    {@const lotSize = part.quantity ?? 1}
    {@const resolved = breakdown.find(row => row.index === index)}
    {@const quantity = resolved?.quantity ?? lotSize * recipients}
    {@const consumed = resolved?.consumed ?? part.consumed !== false}
    <fieldset>
      <legend>{part.description} <strong>× {quantity}</strong></legend>
      {#if part.cost || !consumed}
        <p>{!consumed ? 'Si conserva al lancio' : ''}{!consumed && part.cost ? ' · ' : ''}
          {#if part.cost}Valore minimo {lotSize === 1 ? 'per unità' : `per ${lotSize} unità`} · {formatCoins({[part.cost.currency]: part.cost.amount})}{/if}</p>
      {/if}
      {#if createdPart === index}
        <p>Origine Creazione attestata al tavolo.</p>
      {:else if part.item}
        <label>Unità dall’inventario
          <select aria-label={'Inventario per ' + part.description} value={choice?.itemId ?? ''}
            onchange={event => onchange({index, itemId: event.currentTarget.value || undefined})}>
            <option value="">Scegli dall’inventario</option>
            {#each options as candidate (candidate.id)}
              <option value={candidate.id} disabled={candidate.meetsValue === false || candidate.quantity < quantity}>
                {candidate.name} · {candidate.quantity}{candidate.meetsValue === false ? ' · Valore insufficiente'
                  : candidate.quantity < quantity ? ' · Quantità insufficiente' : ''}
              </option>
            {/each}
          </select>
        </label>
        {#if !options.length}<p>Occorre procurarsi questa componente nell’inventario.</p>
        {:else if item && part.cost && item.meetsValue == null}
          <label class="check"><input type="checkbox" checked={choice?.attested ?? false}
            onchange={event => onchange({index, itemId: item.id, attested: event.currentTarget.checked})} />
            Confermo il valore richiesto {lotSize === 1 ? 'per ogni unità' : `per ogni gruppo di ${lotSize} unità`}.
          </label>
        {/if}
      {:else}
        <label class="check"><input type="checkbox" checked={choice?.attested ?? false}
          onchange={event => onchange({index, attested: event.currentTarget.checked})} />
          Confermo disponibilità e valore al tavolo.
        </label>
      {/if}
    </fieldset>
  {/each}
</section>

<style>
  .materials{display:grid;gap:.45rem;min-width:0}
  h5{margin:0;color:var(--ink);font:650 var(--label-size)/1.3 var(--sans)}
  fieldset{display:grid;gap:.35rem;min-inline-size:0;margin:0;padding:.1rem .5rem .3rem;border:1px solid var(--border);border-radius:var(--radius-control)}
  legend{max-inline-size:100%;padding-inline:.2rem;overflow-wrap:anywhere;font-weight:650;font-size:var(--label-size)}
  legend strong{white-space:nowrap;font-variant-numeric:tabular-nums}
  p{margin:0;color:var(--muted);font-size:var(--caption-size)}
  label{display:grid;gap:.15rem;min-width:0;font-size:var(--label-size)}
  label.check{display:flex;align-items:center;gap:.4rem;min-height:var(--control-min)}
  select{font:inherit;color:var(--ink);background:var(--bg);border:1px solid var(--border-strong);border-radius:var(--radius-control);
    padding:.46rem .6rem;min-height:var(--control-min);width:100%;min-width:0}
  input[type="checkbox"]{margin:0;width:1rem;height:1rem;flex:none;accent-color:var(--accent)}
</style>
