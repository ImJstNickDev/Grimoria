<script lang="ts">
  import BlockDocument from './BlockDocument.svelte';
  import type { Option, Variable } from './graph';
  let { label, type, value, onChange, campaignId, choices = [] }: { label: string; type: Variable['type']; value: unknown; onChange: (value: Variable['initial']) => void; campaignId?: string; choices?: Option[] } = $props();
  const result = $derived((value ?? {}) as { total?: number; outcome?: string });
  const list = $derived(Array.isArray(value) ? value : []);
</script>

{#if type === 'boolean'}
  <label>{label}<select aria-label={label} value={value === true ? 'true' : 'false'} onchange={(event) => onChange(event.currentTarget.value === 'true')}>
    <option value="false">Falso</option><option value="true">Vero</option>
  </select></label>
{:else if type === 'number' || type === 'integer'}
  <label>{label}<input type="number" step={type === 'integer' ? 1 : 'any'} value={typeof value === 'number' ? value : ''} oninput={(event) => {
    if (!event.currentTarget.value) onChange(undefined);
    else if (Number.isFinite(event.currentTarget.valueAsNumber)) onChange(type === 'integer' ? Math.trunc(event.currentTarget.valueAsNumber) : event.currentTarget.valueAsNumber);
  }} /></label>
{:else if type === 'rollResult'}
  <label>Totale fisico<input type="number" step="1" value={result.total ?? ''} oninput={(event) => {
    if (Number.isInteger(event.currentTarget.valueAsNumber)) onChange({ ...result, total: event.currentTarget.valueAsNumber });
  }} /></label>
  <label>Esito<select aria-label="Esito" value={result.outcome ?? ''} onchange={(event) => onChange({ ...result, outcome: event.currentTarget.value })}><option value="">Scegli un esito</option><option value="success">Successo</option><option value="failure">Fallimento</option></select></label>
{:else if type === 'reference' && campaignId}
  <fieldset class="ne-condition"><legend>{label}</legend>
    <BlockDocument {campaignId} params={(value ?? {}) as Record<string, unknown>} libraryOnly onChange={(patch) => {
      const next = { ...(value as Record<string, unknown> | undefined), ...patch };
      onChange(next.documentId ? { type: 'document', documentId: next.documentId, versionId: next.versionId } : undefined);
    }} />
  </fieldset>
{:else if ['choices', 'choiceSet'].includes(type)}
  {#if choices.length}<fieldset class="ne-condition"><legend>{label}</legend>
    {#each choices as item (item.id)}<label class="n-check"><input type="checkbox" checked={list.includes(item.id)} onchange={(event) => onChange(event.currentTarget.checked ? [...list, item.id] : list.filter((id) => id !== item.id))} />{item.label}</label>{/each}
  </fieldset>
  {:else}<label>{label}<textarea rows="2" placeholder="Un nome di scelta per riga" value={list.join('\n')} onchange={(event) => onChange(event.currentTarget.value.split('\n').map((entry) => entry.trim()).filter(Boolean))}></textarea></label>{/if}
{:else if type === 'choice' && choices.length}
  <label>{label}<select aria-label={label} value={value ?? ''} onchange={(event) => onChange(event.currentTarget.value || undefined)}>
    <option value="">Scegli</option>{#each choices as item (item.id)}<option value={item.id}>{item.label}</option>{/each}
  </select></label>
{:else}
  <label>{label}<input type="text" value={typeof value === 'string' ? value : ''} oninput={(event) => onChange(event.currentTarget.value)} /></label>
{/if}
