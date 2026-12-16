<script lang="ts">
  import { readInventory, type Item } from '../game/inventory/api';
  import type { AttackRedirect } from './rolls';

  let { campaignId, candidates, value = $bindable() }: {
    campaignId: string;
    candidates: {characterId: string; name: string}[];
    value?: AttackRedirect;
  } = $props();
  let characterId = $state('');
  let shields = $state<Item[]>([]);
  let error = $state(false);
  $effect(() => {
    const character = characterId;
    shields = [];
    error = false;
    if (!character) return;
    const ctl = new AbortController();
    readInventory(campaignId, character, ctl.signal).then(result => {
      if (!ctl.signal.aborted) {
        shields = result.items.filter(item => item.gear?.attackRedirection && item.gear.equipped
          && (!item.gear.requiresAttunement || item.gear.attuned));
      }
    }).catch(() => {
      if (!ctl.signal.aborted) error = true;
    });
    return () => ctl.abort();
  });
</script>

{#if candidates.length}
  <label>
    Chi devia l’attacco
    <select value={value?.characterId ?? characterId} onchange={event => {
      characterId = event.currentTarget.value;
      value = undefined;
    }}>
      <option value="">Nessuna deviazione</option>
      {#each candidates as person (person.characterId)}<option value={person.characterId}>{person.name}</option>{/each}
    </select>
  </label>
  {#if error}<small role="status">Inventario dello scudo non disponibile.</small>{/if}
  {#if characterId && shields.length}
    <label>
      Scudo della reazione
      <select value={value?.itemId ?? ''} onchange={event => {
        const shield = shields.find(item => item.id === event.currentTarget.value);
        value = shield ? {characterId, itemId: shield.id, itemRevision: shield.revision,
          distanceFeet: undefined, held: false, reactionConfirmed: false} : undefined;
      }}>
        <option value="">Seleziona uno scudo equipaggiato</option>
        {#each shields as shield (shield.id)}<option value={shield.id}>{shield.name}</option>{/each}
      </select>
    </label>
  {/if}
  {#if value}
    <label>Distanza dal bersaglio originale in piedi
      <input type="number" min="0" max="5" step="1" bind:value={value.distanceFeet} />
    </label>
    <label><input type="checkbox" bind:checked={value.held} /> Il personaggio impugna lo scudo</label>
    <label><input type="checkbox" bind:checked={value.reactionConfirmed} /> Il giocatore ha confermato la reazione</label>
  {/if}
{/if}
