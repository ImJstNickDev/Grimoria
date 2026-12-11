<script lang="ts">
  import { onDestroy } from 'svelte';
  import { latestRequest } from '../campaigns/view';
  import { catalogError, readEntry, type CatalogDetail, type Language } from './api';
  import EntryFacts from './EntryFacts.svelte';

  let {campaignId, detail, language}: {campaignId: string; detail: CatalogDetail; language?: Language} = $props();
  const requests = latestRequest();
  onDestroy(requests.cancel);

  let lookup = $state.raw<CatalogDetail>();
  let entry = $derived(lookup ?? detail);
  let total = $state<number>();
  let busy = $state(false);
  let error = $state('');
  const valid = $derived(Number.isInteger(total) && total! >= -2147483648 && total! <= 2147483647);
  const columns = $derived(strings(entry.data.columns));
  const notes = $derived(strings(entry.data.notes));
  const rows = $derived(Array.isArray(entry.data.rows) ? entry.data.rows.map(row => strings(row?.cells)) : []);
  const facts = $derived(Object.fromEntries(Object.entries(entry.data)
    .filter(([name]) => !['columns', 'rows', 'physicalLookup', 'notes'].includes(name))));
  const result = $derived(lookup?.physicalLookupResult);

  function strings(value: unknown): string[] {
    return Array.isArray(value) ? value.filter(item => typeof item === 'string') : [];
  }

  async function resolve() {
    if (!detail.canLookupPhysicalTotal || !valid || total === undefined || busy) return;
    const request = requests.begin();
    busy = true;
    lookup = undefined;
    error = '';
    try {
      const found = await readEntry(campaignId, {
        entryId: detail.id, releaseId: detail.releaseId, revision: detail.revision, physicalTotal: total,
      }, language, request.signal);
      if (request.current()) lookup = found;
    } catch (issue) {
      if (request.current()) error = catalogError(issue, 'Impossibile consultare la tabella.');
    } finally {
      if (request.current()) busy = false;
    }
  }
</script>

<section class="catalog-stack" aria-label="Tabella del Compendium">
  {#if notes.length}
    <ul class="table-notes" lang={entry.language}>
      {#each notes as note}<li>{note}</li>{/each}
    </ul>
  {/if}
  {#if detail.canLookupPhysicalTotal}
    <form class="catalog-actions" aria-busy={busy} onsubmit={(event) => { event.preventDefault(); void resolve(); }}>
      <label class="shell-field">Totale del tiro fisico
        <input type="number" step="1" min="-2147483648" max="2147483647" bind:value={total} disabled={busy} />
      </label>
      <button type="submit" class="shell-button" disabled={!valid || busy}>Trova esito</button>
    </form>
    <div role="status">
      {#if result?.rowIndex === null}
        <p>Nessun esito disponibile per {result.total}.</p>
      {:else if result}
        <p>Esito per {result.total}{result.houseRule ? ' · Regola del tavolo' : ''}</p>
        <dl class="lookup-result" lang={entry.language}>
          {#each columns as column, index}
            <div><dt>{column}</dt><dd>{rows[result.rowIndex!]?.[index]}</dd></div>
          {/each}
        </dl>
      {/if}
    </div>
    {#if error}<p class="shell-alert" role="alert">{error}</p>{/if}
  {/if}
  {#if columns.length && rows.length}
    <!-- svelte-ignore a11y_no_noninteractive_tabindex (La regione deve poter scorrere da tastiera.) -->
    <div class="table-scroll" role="region" aria-label="Righe della tabella" tabindex="0">
      <table lang={entry.language}>
        <thead><tr>{#each columns as column}<th scope="col">{column}</th>{/each}</tr></thead>
        <tbody>
          {#each rows as row, index}
            <tr class:matched={index === result?.rowIndex}>
              {#each row as cell}<td>{cell}</td>{/each}
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {:else}
    <p class="catalog-muted">Nessuna riga disponibile.</p>
  {/if}
  {#if Object.keys(facts).length}<EntryFacts data={facts} language={entry.language} />{/if}
</section>

<style>
  .table-scroll { overflow-x: auto; min-width: 0; }
  table { width: 100%; border-collapse: collapse; }
  th, td { padding: .5rem .65rem; border-block-end: 1px solid var(--border); text-align: start; white-space: pre-wrap; overflow-wrap: anywhere; }
  th { min-width: 8.5rem; color: var(--muted); }
  .matched { box-shadow: inset .22rem 0 var(--accent); }
  .table-notes { margin: 0; padding-inline-start: 1.25rem; white-space: pre-wrap; }
  .lookup-result { margin-block: .35rem 0; display: grid; gap: .35rem; }
  .lookup-result dt { color: var(--muted); }
  .lookup-result dd { margin: 0; white-space: pre-wrap; }
</style>
