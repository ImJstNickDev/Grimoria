<script lang="ts">
  import {errorMessage} from '../../ui/api';
  import {readInventory, type Item} from '../inventory/api';
  import type {CastFormGear} from './api';

  let {campaignId, characterId, policy, busy, selection = $bindable({})}: {
    campaignId: string; characterId: string; policy: 'chosen' | 'adapted'; busy: boolean; selection?: CastFormGear;
  } = $props();

  let items = $state<Item[]>([]);
  let error = $state('');
  $effect(() => {
    const controller = new AbortController();
    items = [];
    error = '';
    void readInventory(campaignId, characterId, controller.signal).then(result => {
      if (!controller.signal.aborted) items = result.items;
    }).catch(reason => {
      if (!controller.signal.aborted) error = errorMessage(reason, 'Impossibile leggere l’equipaggiamento.');
    });
    return () => controller.abort();
  });

  function change(item: Item, choice: string) {
    const worn = (selection.worn ?? []).filter(id => id !== item.id);
    const dropped = (selection.dropped ?? []).filter(row => row.itemId !== item.id);
    if (choice === 'worn') worn.push(item.id);
    if (choice === 'drop') dropped.push({itemId:item.id, revision:item.revision});
    selection = {worn,dropped};
  }
</script>

{#if items.length}
  <details>
    <summary>Equipaggiamento</summary>
    {#each items as item (item.id)}
      <label class="shell-field">{item.apparentName ?? item.name}
        <select disabled={busy}
          value={selection.dropped?.some(row => row.itemId === item.id) ? 'drop' : selection.worn?.includes(item.id) ? 'worn' : ''}
          onchange={event => change(item, event.currentTarget.value)}>
          <option value="">{policy === 'adapted' ? 'Si adatta alla forma' : 'Si fonde con la forma'}</option>
          {#if policy === 'chosen'}<option value="worn">Resta indossato</option>{/if}
          <option value="drop">Cade a terra</option>
        </select>
      </label>
    {/each}
  </details>
{/if}
{#if error}<p class="campaign-problem" role="alert">{error}</p>{/if}
