<script lang="ts">
  import Field from './fields/Field.svelte';
  import TableFields from './fields/TableFields.svelte';
  import { dataSchema, progressPreview, resolveSchema, updateProperty } from './fields/schema';
  import type { CatalogReference, DraftData } from './fields/schema';

  let { kind, data, onChange, references = [] }: {
    kind: string;
    data: DraftData;
    onChange: (data: DraftData) => void;
    references?: CatalogReference[];
  } = $props();

  let schema = $derived(dataSchema(kind));
  let fields = $derived(Object.entries(schema ? resolveSchema(schema).properties ?? {} : {}));
  let progression = $derived(progressPreview(data));
  let names = $derived(new Map(references.map((reference) => [reference.id, reference.name])));
</script>

{#if kind === 'table' && schema}
  <div class="table-fields"><TableFields {schema} {data} {onChange} {references} /></div>
{:else if fields.length}
  <div class="typed-fields">
    {#each fields as [field, property] (field)}
      <Field {field} schema={property} value={data[field]} {references}
        required={schema?.required?.includes(field)}
        onChange={(value) => onChange(updateProperty(data, field, value))} />
    {/each}
  </div>
{/if}

{#if progression.length}
  <section class="summary" aria-label="Anteprima delle concessioni">
    <h3>Anteprima delle concessioni</h3>
    <ol class="progression">
      {#each progression as row}
        <li>
          <strong>Livello {row.level}</strong>
          {#if row.references.length || row.descriptions.length}
            <ul>
              {#each row.references as reference}
                <li>{names.get(reference) ?? reference}</li>
              {/each}
              {#each row.descriptions as description}
                <li>{description}</li>
              {/each}
            </ul>
          {/if}
        </li>
      {/each}
    </ol>
  </section>
{/if}

<style>
  .table-fields { display: grid; gap: .7rem; min-width: 0; }
  .typed-fields {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 12rem), 1fr));
    gap: .7rem;
    min-width: 0;
  }
  .summary { margin-block-start: 1rem; }
  .summary h3 { margin-block: 0 .45rem; font-size: 1rem; }
  .progression { padding-inline-start: 0; list-style: none; }
  .progression > li { padding-block: .35rem; border-bottom: 1px solid var(--border); }
</style>
