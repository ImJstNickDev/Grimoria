<script lang="ts" module>
  import type { EntryRef } from '../builder/api';

  export type ToolOption = { reference: EntryRef; name: string; source: string };

  export function toolCheck(option: ToolOption) {
    return { kind: 'tool' as const, tool: Array.from(option.name.trim()).slice(0, 125).join(''),
      toolReference: option.reference };
  }
</script>

<script lang="ts">
  import { referenceKey } from '../builder/api';
  import { read } from './api';

  let { campaignId, selected = $bindable() }: {
    campaignId: string; selected?: ToolOption;
  } = $props();

  let options = $state.raw<ToolOption[]>([]);
  let failed = $state(false);
  let loading = $state(true);
  const selectedKey = $derived(selected ? referenceKey(selected.reference) : '');

  $effect(() => {
    const controller = new AbortController();
    loading = true;
    failed = false;
    read<{ tools: ToolOption[] }>(campaignId, '/rolls/tool-options', controller.signal)
      .then(result => {
        if (controller.signal.aborted) return;
        options = result.tools;
        loading = false;
      })
      .catch(() => {
        if (controller.signal.aborted) return;
        failed = true;
        loading = false;
      });
    return () => controller.abort();
  });

  function select(event: Event) {
    const key = (event.currentTarget as HTMLSelectElement).value;
    selected = options.find(option => referenceKey(option.reference) === key);
  }
</script>

<label>Strumento pertinente alla prova (catalogo)
  <select value={selectedKey} onchange={select} disabled={loading}>
    <option value="">{loading ? 'Caricamento…' : 'Scegli uno strumento'}</option>
    {#if selected && !options.some(option => referenceKey(option.reference) === selectedKey)}
      <option value={selectedKey}>{selected.name} · {selected.source}</option>
    {/if}
    {#each options as option (referenceKey(option.reference))}
      <option value={referenceKey(option.reference)}>{option.name} · {option.source}</option>
    {/each}
  </select>
</label>
{#if failed}<p class="shell-hint" role="status">Catalogo degli strumenti non disponibile.</p>{/if}
