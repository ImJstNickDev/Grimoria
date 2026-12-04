<script lang="ts">
  import Icon from '../../ui/Icon.svelte';
  import TypedValue from './TypedValue.svelte';
  import type { RunAction, RunPath } from './engine-api';
  import type { Option, Variable } from './graph';

  let { campaignId, path, participantName, busy, onAction, history }: {
    campaignId: string; path?: RunPath; participantName: (id: string) => string; busy: boolean;
    onAction: (action: RunAction['action'], details: Omit<RunAction, 'action'>) => Promise<void>;
    history?: { activationId: string; participantId: string; response: unknown; correctionKind?: 'prompt' | 'roll'; title?: string; kind?: string; correctedResponse?: unknown; options?: Option[] };
  } = $props();
  let participant = $state(''), answer = $state<Variable['initial']>(), values = $state<Record<string, Variable['initial']>>({});
  const kind = $derived(path?.kind ?? history?.kind);
  const choices = $derived(path?.options ?? history?.options ?? []);
  const recorded = $derived(Object.keys(path?.responses ?? {}));
  const type = $derived<Variable['type']>(history?.correctionKind === 'roll' ? 'integer' :
    kind === 'multiple' ? 'choiceSet' : kind === 'number' ? 'number' : kind === 'confirm' ? 'boolean' : choices.length ? 'choice' : 'text');
  $effect(() => {
    if (!history) return;
    participant = history.participantId;
    answer = (history.correctedResponse ?? history.response) as Variable['initial'];
  });
  function select(id: string) {
    participant = id;
    const response = path?.responses?.[id];
    answer = response && typeof response === 'object' && 'value' in response ? response.value as Variable['initial'] : response as Variable['initial'];
  }
  async function correct() {
    const activationId = path?.activationId ?? history?.activationId;
    if (!activationId || !participant || answer === undefined || answer === null) return;
    await onAction('correct', { activationId, participantId: participant, value: answer });
  }
</script>

{#if path?.editableVariables?.length}
  <details class="n-tools ne-intervention">
    <summary>Imposta un valore per l’attesa</summary>
    {#each path.editableVariables as item (item.id)}
      <form class="ne-variable-update" onsubmit={(event) => {
        event.preventDefault();
        if (path?.activationId && Object.hasOwn(values, item.id) && values[item.id] !== undefined) void onAction('updateVariable', { activationId: path.activationId, value: { variable: item.id, value: values[item.id] } });
      }}>
        <TypedValue {campaignId} label={item.id} type={item.type} value={Object.hasOwn(values, item.id) ? values[item.id] : item.value} onChange={(value) => values[item.id] = value} />
        <button type="submit" disabled={busy || values[item.id] === undefined}>Applica valore</button>
      </form>
    {/each}
  </details>
{/if}
{#if (path?.activationId && recorded.length) || history?.correctionKind}
  <details class="n-tools ne-intervention">
    <summary>{history?.title ? 'Correggi · ' + history.title : 'Correggi una risposta'}</summary>
    <form class="ne-correction" onsubmit={(event) => { event.preventDefault(); if (!busy) void correct(); }}>
      {#if !history}
        <label>Partecipante<select aria-label="Partecipante da correggere" value={participant} onchange={(event) => select(event.currentTarget.value)}>
          <option value="">Scegli un partecipante</option>
          {#each recorded as id (id)}<option value={id}>{participantName(id)}</option>{/each}
        </select></label>
      {/if}
      {#if participant}<TypedValue {campaignId} label={history?.correctionKind === 'roll' ? 'Totale corretto' : 'Risposta corretta'} {type} value={answer} {choices} onChange={(value) => answer = value} />
        <button type="submit" class="n-primary" disabled={busy || answer === undefined || answer === null}><Icon name="check" size={17} />Registra correzione</button>{/if}
    </form>
  </details>
{/if}
