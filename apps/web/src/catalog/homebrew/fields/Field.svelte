<script lang="ts">
  import Field from './Field.svelte';
  import {
    discriminant, fieldLabel, initialValue, kindLabel, objectFields, optionLabel,
    record, resolveSchema, updateProperty, variantIndex, variants,
  } from './schema';
  import type { CatalogReference, FieldSchema } from './schema';

  let {
    field, schema: unresolved, value, onChange, required = false, references = [], hideLabel = false, parent,
  }: {
    field: string;
    schema: FieldSchema;
    value: unknown;
    onChange: (value: unknown) => void;
    required?: boolean;
    references?: CatalogReference[];
    hideLabel?: boolean;
    parent?: string;
  } = $props();

  const uid = $props.id();
  let schema = $derived(resolveSchema(unresolved));
  let label = $derived(schema.title ?? fieldLabel(field, parent));
  let branches = $derived(variants(schema));
  let selected = $derived(variantIndex(value, branches));
  let branch = $derived(branches[selected]);
  let object = $derived(record(value));
  let properties = $derived(objectFields(schema, object));
  let rows = $derived(Array.isArray(value) ? value : []);
  let item = $derived(schema.items);
  let targets = $derived(schema['x-target-kinds']);
  let matchingReferences = $derived((targets || field === 'target')
    ? references.filter((reference) => !targets?.length || targets.includes(reference.kind))
    : []);
  let multiline = $derived(['description', 'text', 'body', 'notes', 'outcome'].includes(field)
    || (schema.maxLength ?? 0) >= 500);
  let textValue = $derived(typeof value === 'string' ? value : '');
  let addItem = $derived(({
    actions: 'azione', categories: 'categoria di talento', choices: 'gruppo di scelta',
    components: 'componente', effects: 'effetto',
    entries: parent === 'featChoices' ? 'talento' : parent === 'list' ? 'incantesimo' : 'voce',
    featChoices: 'scelta di talenti', features: 'privilegio', grants: 'concessione', levels: 'livello', modifiers: 'modificatore',
    multiclassChoices: 'scelta multiclasse', multiclassGrants: 'concessione multiclasse',
    multiclassPrerequisites: 'prerequisito multiclasse', replacements: 'sostituzione', slots: 'slot incantesimo',
    options: 'opzione', prerequisites: 'prerequisito', references: 'riferimento', resources: 'risorsa',
    saves: 'tiro salvezza', sections: 'sezione', subclasses: 'sottoclasse', tags: 'etichetta',
    traits: 'tratto',
  } as Record<string, string>)[field] ?? label.toLocaleLowerCase('it'));

  function setText(next: string) {
    onChange(next || (required ? '' : undefined));
  }

  function changeVariant(next: string) {
    if (next === '') {
      onChange(undefined);
      return;
    }
    const variant = branches[Number(next)];
    if (!variant) return;

    const defaults = initialValue(variant);
    if (variant.type !== 'object') {
      onChange(defaults);
      return;
    }

    const compatible = Object.entries(record(value)).filter(([key, existing]) => {
      const field = variant.properties?.[key];
      const previous = branch?.properties?.[key] ?? schema.properties?.[key];
      return field && previous && resolveSchema(field).const === undefined
        && JSON.stringify(resolveSchema(field)) === JSON.stringify(resolveSchema(previous))
        && existing !== undefined;
    });
    onChange({ ...record(defaults), ...Object.fromEntries(compatible) });
  }

  function branchLabel(variant: FieldSchema) {
    const tag = discriminant(variant);
    const option = variant.const ?? (tag && resolveSchema(tag[1]).const);
    return variant.title ?? (option !== undefined ? optionLabel(option) : fieldLabel(variant.type ?? 'choice'));
  }

  function replaceRow(index: number, next: unknown) {
    onChange(rows.map((row, current) => current === index ? next ?? '' : row));
  }

  function removeRow(index: number) {
    const remaining = rows.filter((_, current) => current !== index);
    onChange(remaining.length || required ? remaining : undefined);
  }
</script>

{#if branches.length}
  <div class="field variant">
    <label for={uid}>{label}</label>
    <select id={uid} value={selected < 0 ? '' : String(selected)} onchange={(event) => changeVariant(event.currentTarget.value)}>
      <option value="" disabled={required}>{required ? 'Scegli un tipo' : 'Non specificato'}</option>
      {#each branches as variant, index}
        <option value={String(index)}>{branchLabel(variant)}</option>
      {/each}
    </select>
    {#if branch && (branch.type !== 'object' || Object.values(branch.properties ?? {}).some((property) => resolveSchema(property).const === undefined))}
      <Field {field} schema={branch} {value} {onChange} required hideLabel {references} {parent} />
    {/if}
  </div>
{:else if schema.type === 'object'}
  {#if value === undefined && !required}
    <button class="field-action add" type="button" onclick={() => onChange(initialValue(schema))}>Aggiungi {label.toLocaleLowerCase('it')}</button>
  {:else}
    <fieldset class="field group">
      {#if !hideLabel}<legend>{label}</legend>{/if}
      {#if field === 'featChoices'}<small>Seleziona tutti i talenti ammissibili, specifica categorie o aggiungi singoli talenti.</small>{/if}
      <div class="object-fields">
        {#each properties as [key, property] (key)}
          <Field field={key} schema={property} value={object[key]} required={schema.required?.includes(key)} parent={field}
            onChange={(next) => onChange(updateProperty(object, key, next))} {references} />
        {/each}
      </div>
      {#if !required}
        <button class="field-action" type="button" onclick={() => onChange(undefined)}>Rimuovi {label.toLocaleLowerCase('it')}</button>
      {/if}
    </fieldset>
  {/if}
{:else if schema.type === 'array' && item}
  {#if !rows.length && !required}
    <button class="field-action add" type="button" onclick={() => onChange([initialValue(item!)])}>Aggiungi {addItem}</button>
  {:else}
    <fieldset class="field group">
      <legend>{label}</legend>
      {#each rows as row, index}
        <div class="array-row">
          <div class="row-controls">
            <span>Voce {index + 1}</span>
            <div class="row-actions">
              <button class="field-action" type="button" onclick={() => removeRow(index)} aria-label={`Rimuovi la voce ${index + 1} da ${label}`}>Rimuovi</button>
            </div>
          </div>
          <Field {field} schema={item} value={row} required hideLabel {references} {parent} onChange={(next) => replaceRow(index, next)} />
        </div>
      {/each}
      {#if schema.maxItems === undefined || rows.length < schema.maxItems}
        <button class="field-action add" type="button" onclick={() => onChange([...rows, initialValue(item!)])}>Aggiungi {addItem}</button>
      {/if}
    </fieldset>
  {/if}
{:else if schema.const !== undefined && !required}
  <div class="field">
    <label class="checkbox">
      <input type="checkbox" checked={value === schema.const} onchange={(event) => onChange(event.currentTarget.checked ? schema.const : undefined)} />{label}
    </label>
  </div>
{:else if schema.enum}
  <div class="field">
    <label for={uid}>{label}</label>
    <select id={uid}
      value={schema.enum.findIndex((option) => option === value) === -1 ? '' : String(schema.enum.findIndex((option) => option === value))}
      onchange={(event) => onChange(event.currentTarget.value === '' ? undefined : schema.enum?.[Number(event.currentTarget.value)])}>
      <option value="" disabled={required}>Scegli</option>
      {#each schema.enum as option, index}
        <option value={String(index)}>{optionLabel(option)}</option>
      {/each}
    </select>
  </div>
{:else if schema.type === 'boolean'}
  <div class="field">
    {#if required}
      <label class="checkbox"><input type="checkbox" checked={value === true} onchange={(event) => onChange(event.currentTarget.checked)} />{label}</label>
    {:else}
      <label for={uid}>{label}</label>
      <select id={uid} value={typeof value === 'boolean' ? String(value) : ''}
        onchange={(event) => onChange(event.currentTarget.value === '' ? undefined : event.currentTarget.value === 'true')}>
        <option value="">Non specificato</option>
        <option value="true">Sì</option>
        <option value="false">No</option>
      </select>
    {/if}
  </div>
{:else if schema.type === 'number' || schema.type === 'integer'}
  <div class="field">
    <label for={uid}>{label}</label>
    <input id={uid} type="number" value={typeof value === 'number' ? value : undefined}
      min={schema.minimum ?? (schema.type === 'integer' && schema.exclusiveMinimum !== undefined ? schema.exclusiveMinimum + 1 : undefined)} max={schema.maximum} step={schema.type === 'integer' ? 1 : 'any'}
      oninput={(event) => {
        const next = event.currentTarget.valueAsNumber;
        onChange(Number.isNaN(next) ? undefined : next);
      }} />
  </div>
{:else if schema.type === 'string'}
  <div class="field">
    <label for={uid}>{label}</label>
    {#if multiline && !targets && field !== 'target'}
      <textarea id={uid} value={textValue} rows="3" oninput={(event) => setText(event.currentTarget.value)}></textarea>
    {:else}
      <input id={uid} type="text" value={textValue} list={matchingReferences.length ? `${uid}-choices` : undefined}
        autocomplete="off" oninput={(event) => setText(event.currentTarget.value)} />
      {#if matchingReferences.length}
        <datalist id={`${uid}-choices`}>
          {#each matchingReferences as reference (reference.id)}
            <option value={reference.id}>{reference.name}</option>
          {/each}
        </datalist>
      {/if}
    {/if}
    {#if targets?.length}
      <small>Voci ammesse: {targets.map(kindLabel).join(', ')}</small>
    {/if}
  </div>
{/if}

<style>
  .field { display: grid; align-content: start; gap: .35rem; min-width: 0; }
  .group, .variant { grid-column: 1 / -1; }
  .group {
    margin: 0;
    padding: .65rem .75rem .75rem;
    border: 1px solid var(--border);
    border-radius: .45rem;
  }
  .group:not(:has(legend)) { border: 0; padding: 0; }
  .object-fields {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 12rem), 1fr));
    gap: .7rem;
    min-width: 0;
  }
  label, legend, small, .row-controls { color: var(--muted); font-size: .86rem; }
  label, legend, .row-controls > span { font-weight: 600; }
  legend { padding-inline: .25rem; }
  input:not([type=checkbox]), select, textarea {
    min-height: 2.65rem;
    width: 100%;
    min-width: 0;
    padding: .45rem .6rem;
    border: 1px solid var(--border);
    border-radius: .35rem;
    background: var(--bg);
    color: var(--ink);
  }
  textarea { resize: vertical; }
  .checkbox { display: flex; align-items: center; gap: .45rem; min-height: 2.65rem; }
  .array-row {
    display: grid;
    min-width: 0;
    gap: .45rem;
    padding: .6rem;
    border: 1px solid var(--border);
    border-radius: .35rem;
  }
  .row-controls { display: flex; flex-wrap: wrap; justify-content: space-between; align-items: center; gap: .35rem; }
  .row-actions { display: flex; flex-wrap: wrap; gap: .3rem; }
  .field-action {
    width: fit-content;
    min-height: 2rem;
    padding: .25rem .55rem;
    border: 1px solid var(--border);
    border-radius: .35rem;
    background: var(--bg);
    color: var(--ink);
    cursor: pointer;
    font-size: .86rem;
  }
  .field-action:disabled { opacity: .48; cursor: default; }
  .add { margin-block: .2rem; }
</style>
