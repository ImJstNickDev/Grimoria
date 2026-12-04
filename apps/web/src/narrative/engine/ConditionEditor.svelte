<script lang="ts">
  import ConditionEditor from './ConditionEditor.svelte';
  import TypedValue from './TypedValue.svelte';
  import Icon from '../../ui/Icon.svelte';
  import { choiceOptions, initialValue, type Condition, type Graph, type Variable } from './graph';
  let { campaignId, graph, condition, onChange, depth = 1 }: {
    campaignId: string; graph: Graph; condition?: Condition; onChange: (condition: Condition) => void; depth?: number;
  } = $props();
  const labels = { eq: 'È uguale a', ne: 'È diverso da', lt: 'È minore di', lte: 'È al massimo', gt: 'È maggiore di', gte: 'È almeno', contains: 'Contiene', in: 'È uno di questi valori', exists: 'Ha un valore', missing: 'È senza valore' };
  const test = $derived(condition && typeof condition === 'object' && !('conditions' in condition) ? condition : undefined);
  const group = $derived(condition && typeof condition === 'object' && 'conditions' in condition && Array.isArray(condition.conditions) ? condition : undefined);
  const type = $derived(graph.variables.find((item) => item.id === test?.variable)?.type);
  const scalar = $derived(type === 'rollResult' && test?.field ? test.field === 'total' ? 'integer' : 'choice' : type);
  const options = $derived(type === 'rollResult' && test?.field === 'outcome' ? [{ id: 'success', label: 'Successo' }, { id: 'failure', label: 'Fallimento' }] : choiceOptions(graph, test?.variable));
  const ops = $derived(Object.entries(labels).filter(([id]) => {
    if (['exists', 'missing', 'eq', 'ne', 'in'].includes(id)) return true;
    if (['lt', 'lte', 'gt', 'gte'].includes(id)) return scalar === 'integer' || scalar === 'number';
    return ['text', 'choiceSet', 'choices'].includes(scalar ?? '');
  }));
  const operandType = $derived(test?.operator === 'contains' && (scalar === 'choices' || scalar === 'choiceSet') ? 'choice' : scalar);
  const list = $derived(test?.operator === 'in' && Array.isArray(test.value) ? test.value as Variable['initial'][] : []);
  const empty = (): Condition => ({ variable: '', operator: 'exists' });
  function select(variable: string) {
    const kind = graph.variables.find((item) => item.id === variable)?.type;
    const relevant = kind === 'rollResult' ? 'integer' : kind;
    onChange({ variable, operator: relevant === 'reference' || relevant === 'choice' || !relevant ? 'exists' : 'eq', ...(kind === 'rollResult' ? { field: 'total' as const } : {}), ...((relevant && !['reference', 'choice'].includes(relevant)) ? { value: initialValue(relevant) } : {}) });
  }
  function operator(next: keyof typeof labels) {
    if (!test || !scalar) return;
    const compared = next === 'contains' && (scalar === 'choices' || scalar === 'choiceSet') ? 'choice' : scalar;
    const value = initialValue(compared) ?? options[0]?.id;
    onChange({ ...test, operator: next, value: ['exists', 'missing'].includes(next) ? undefined : next === 'in' ? (value === undefined ? [] : [value]) : value });
  }
  function clause(index: number, next: Condition) {
    if (group) onChange({ ...group, conditions: group.conditions.map((item, position) => position === index ? next : item) });
  }
  function remove(index: number) {
    if (!group) return;
    const conditions = group.conditions.filter((_, position) => position !== index);
    onChange(conditions.length === 1 ? conditions[0] : { ...group, conditions });
  }
</script>

<div class="ne-condition-editor" class:ne-condition-group={!!group}>
  {#if group}
    {@const junction = group}
    <label>Verifica le condizioni<select aria-label="Verifica le condizioni" value={junction.operator} onchange={(event) => onChange({ ...junction, operator: event.currentTarget.value as 'and' | 'or' })}><option value="and">Tutte vere (E)</option><option value="or">Almeno una vera (O)</option></select></label>
    {#each junction.conditions as item, index (index)}
      <div class="ne-clause"><ConditionEditor {campaignId} {graph} condition={item} depth={depth + 1} onChange={(next) => clause(index, next)} /><button type="button" class="n-link" onclick={() => remove(index)}><Icon name="x" size={15} />Rimuovi condizione</button></div>
    {/each}
    <button type="button" class="n-link" disabled={junction.conditions.length >= 8} onclick={() => onChange({ ...junction, conditions: [...junction.conditions, empty()] })}><Icon name="plus" size={17} />Aggiungi condizione</button>
  {:else}
    <label>Variabile da verificare<select aria-label="Variabile da verificare" value={test?.variable ?? ''} onchange={(event) => select(event.currentTarget.value)}>
      <option value="">Scegli una variabile</option>{#each graph.variables as variable (variable.id)}<option value={variable.id}>{variable.id}</option>{/each}
    </select></label>
    {#if test && type}
      {@const current = test}
      {#if type === 'rollResult'}<label>Parte del risultato<select aria-label="Parte del risultato" value={current.field ?? 'total'} onchange={(event) => {
        const field = event.currentTarget.value as 'total' | 'outcome';
        onChange({ ...current, field, operator: 'eq', value: field === 'total' ? 0 : 'success' });
      }}><option value="total">Totale fisico</option><option value="outcome">Successo o fallimento</option></select></label>{/if}
      <label>Confronto<select aria-label="Confronto" value={current.operator} onchange={(event) => operator(event.currentTarget.value as keyof typeof labels)}>
        {#each ops as [key, label]}<option value={key}>{label}</option>{/each}
      </select></label>
      {#if current.operator === 'in' && operandType}
        {#each list as item, index (index)}<div class="ne-option-field"><TypedValue {campaignId} label={'Valore ' + (index + 1)} type={operandType} value={item} choices={options} onChange={(value) => onChange({ ...current, value: list.map((existing, position) => position === index ? value : existing) })} /><button type="button" aria-label={'Rimuovi valore ' + (index + 1)} onclick={() => onChange({ ...current, value: list.filter((_, position) => position !== index) })}><Icon name="x" size={16} /></button></div>{/each}
        <button type="button" class="n-link" disabled={list.length === 16} onclick={() => onChange({ ...current, value: [...list, initialValue(operandType!) ?? options[0]?.id ?? null] })}><Icon name="plus" size={16} />Aggiungi valore</button>
      {:else if operandType && !['exists', 'missing'].includes(current.operator)}
        <TypedValue {campaignId} label="Valore di confronto" type={operandType} value={current.value} choices={options} onChange={(value) => onChange({ ...current, value })} />
      {/if}
      {#if depth < 6}<button type="button" class="n-link" onclick={() => onChange({ operator: 'and', conditions: [current, empty()] })}><Icon name="plus" size={16} />Combina con un’altra condizione</button>{/if}
    {/if}
  {/if}
</div>
