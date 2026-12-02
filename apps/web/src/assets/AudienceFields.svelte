<script lang="ts">
  import type { Audience, Character } from './assets';

  let {
    audience = $bindable(),
    characterId = $bindable(),
    characters,
    focusPrefix,
    disabled = false,
  }: {
    audience: Audience;
    characterId: string;
    characters: Character[];
    focusPrefix: string;
    disabled?: boolean;
  } = $props();
</script>

<div class="audience-fields">
  <label class="shell-field">
    Visibilità
    <select data-asset-focus={focusPrefix + '-audience'} bind:value={audience} {disabled}>
      <option value="private">Solo Dungeon Master</option>
      <option value="campaign">Tutta la campagna</option>
      <option value="character" disabled={characters.length === 0 && audience !== 'character'}>Un personaggio</option>
    </select>
  </label>
  {#if audience === 'character'}
    <label class="shell-field">
      Personaggio
      <select data-asset-focus={focusPrefix + '-character'} bind:value={characterId} {disabled} required>
        <option value="">Scegli un personaggio attivo</option>
        {#each characters as character (character.id)}
          <option value={character.id}>{character.name}</option>
        {/each}
      </select>
    </label>
  {/if}
</div>

<style>
  .audience-fields {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 14rem), 1fr));
    gap: .7rem;
    min-width: 0;
  }
</style>
