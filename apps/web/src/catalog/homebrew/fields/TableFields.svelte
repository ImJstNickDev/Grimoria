<script lang="ts">
  import Field from './Field.svelte';
  import { moveRow, record, resolveSchema, tableWithColumns, updateProperty } from './schema';
  import type { CatalogReference, DraftData, FieldSchema } from './schema';

  let { schema, data, onChange, references }: {
    schema: FieldSchema;
    data: DraftData;
    onChange: (data: DraftData) => void;
    references: CatalogReference[];
  } = $props();

  let columns = $derived((Array.isArray(data.columns) ? data.columns : []).map(text));
  let rows = $derived(Array.isArray(data.rows) ? data.rows : []);
  let rowSchema = $derived(schema.properties?.rows?.items);
  let rowProperties = $derived(rowSchema ? resolveSchema(rowSchema).properties : undefined);

  function text(value: unknown) {
    return typeof value === 'string' ? value : '';
  }

  function cell(row: unknown, column: number) {
    const cells = record(row).cells;
    return Array.isArray(cells) ? text(cells[column]) : '';
  }

  function updateColumn(index: number, title: string) {
    onChange({ ...data, columns: columns.map((column, current) => current === index ? title : column) });
  }

  function addColumn() {
    onChange(tableWithColumns(data, [...columns, ''], [...columns.map((_, index) => index), -1]));
  }

  function removeColumn(index: number) {
    onChange(tableWithColumns(data, columns.filter((_, current) => current !== index),
      columns.map((_, current) => current).filter((current) => current !== index)));
  }

  function updateRow(index: number, name: string, value: unknown) {
    onChange({
      ...data,
      rows: rows.map((row, current) => current === index ? updateProperty(record(row), name, value) : row),
    });
  }

  function updateCell(index: number, column: number, value: string) {
    updateRow(index, 'cells', columns.map((_, current) => current === column ? value : cell(rows[index], current)));
  }
</script>

<fieldset>
  <legend>Colonne</legend>
  <div class="columns">
    {#each columns as column, index}
      <div class="column">
        <label>Titolo della colonna {index + 1}
          <input value={column} oninput={(event) => updateColumn(index, event.currentTarget.value)} />
        </label>
        <button type="button" disabled={columns.length < 2} onclick={() => removeColumn(index)}
          aria-label={`Rimuovi la colonna ${index + 1}`}>Rimuovi</button>
      </div>
    {/each}
  </div>
  <button type="button" onclick={addColumn}>Aggiungi colonna</button>
</fieldset>

<fieldset>
  <legend>Righe</legend>
  {#each rows as row, index}
    <div class="row">
      <div class="row-controls">
        <strong>Riga {index + 1}</strong>
        <div class="row-actions">
          <button type="button" disabled={index === 0} onclick={() => onChange({ ...data, rows: moveRow(rows, index, -1) })}
            aria-label={`Sposta la riga ${index + 1} su`}>Su</button>
          <button type="button" disabled={index === rows.length - 1} onclick={() => onChange({ ...data, rows: moveRow(rows, index, 1) })}
            aria-label={`Sposta la riga ${index + 1} giù`}>Giù</button>
          <button type="button" disabled={rows.length < 2}
            onclick={() => onChange({ ...data, rows: rows.filter((_, current) => current !== index) })}
            aria-label={`Rimuovi la riga ${index + 1}`}>Rimuovi</button>
        </div>
      </div>
      <div class="columns">
        {#each columns as column, columnIndex}
          <label>{column || `Colonna ${columnIndex + 1}`}
            <textarea rows="2" value={cell(row, columnIndex)}
              oninput={(event) => updateCell(index, columnIndex, event.currentTarget.value)}></textarea>
          </label>
        {/each}
      </div>
      {#if rowProperties?.roll}
        <Field field="roll" schema={rowProperties.roll} value={record(row).roll} {references}
          onChange={(value) => updateRow(index, 'roll', value)} />
      {/if}
      {#if rowProperties?.references}
        <Field field="references" schema={rowProperties.references} value={record(row).references} {references}
          onChange={(value) => updateRow(index, 'references', value)} />
      {/if}
    </div>
  {/each}
  <button type="button" disabled={!columns.length}
    onclick={() => onChange({ ...data, rows: [...rows, { cells: columns.map(() => '') }] })}>Aggiungi riga</button>
</fieldset>

{#if schema.properties?.dice}
  <Field field="dice" schema={schema.properties.dice} value={data.dice} {references}
    onChange={(value) => onChange(updateProperty(data, 'dice', value))} />
{/if}

{#if columns.length && rows.length}
  <section class="summary" aria-label="Anteprima della tabella">
    <h3>Anteprima della tabella</h3>
    <div class="table-scroll">
      <table>
        <thead>
          <tr>{#each columns as column, index}<th scope="col">{column || `Colonna ${index + 1}`}</th>{/each}</tr>
        </thead>
        <tbody>
          {#each rows as row}
            <tr>{#each columns as _, index}<td>{cell(row, index)}</td>{/each}</tr>
          {/each}
        </tbody>
      </table>
    </div>
  </section>
{/if}

<style>
  fieldset {
    display: grid;
    gap: .55rem;
    margin: 0;
    min-width: 0;
    padding: .65rem .75rem .75rem;
    border: 1px solid var(--border);
    border-radius: .45rem;
  }
  legend { padding-inline: .25rem; }
  legend, label, .row-controls { font-weight: 600; color: var(--muted); font-size: .86rem; }
  .columns {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 12rem), 1fr));
    gap: .65rem;
  }
  .column { display: grid; gap: .35rem; }
  label { display: grid; gap: .35rem; min-width: 0; }
  input, textarea, button { border: 1px solid var(--border); border-radius: .35rem; background: var(--bg); color: var(--ink); }
  input, textarea { width: 100%; min-width: 0; padding: .45rem .6rem; font: 1rem/1.4 var(--sans); }
  textarea { resize: vertical; }
  button { width: fit-content; min-height: 2rem; padding: .25rem .55rem; cursor: pointer; font-size: .86rem; }
  button:disabled { opacity: .48; cursor: default; }
  .row { display: grid; gap: .5rem; padding: .55rem .65rem; border: 1px solid var(--border); border-radius: .35rem; }
  .row-controls { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: .35rem; }
  .row-actions { display: flex; flex-wrap: wrap; gap: .3rem; }
  .summary h3 { margin-block: 0 .45rem; font-size: 1rem; }
  .table-scroll { overflow-x: auto; }
  table { width: 100%; border-collapse: collapse; }
  th, td { padding: .4rem .55rem; border-bottom: 1px solid var(--border); text-align: start; white-space: pre-wrap; }
  th { color: var(--muted); }
</style>
