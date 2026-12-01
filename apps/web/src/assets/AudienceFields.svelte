<script lang="ts">
  import type { Audience, Character } from './assets';

  let {
    audience = $bindable(),
    characterId = $bindable(),
    characters,
    disabled = false,
  }: {
    audience: Audience;
    characterId: string;
    characters: Character[];
    disabled?: boolean;
  } = $props();
</script>

<label>
  Visibilità
  <select bind:value={audience} {disabled}>
    <option value="private">Solo Dungeon Master</option>
    <option value="campaign">Tutta la campagna</option>
    <option value="character" disabled={characters.length === 0 && audience !== 'character'}>Un personaggio</option>
  </select>
</label>
{#if audience === 'character'}
  <label>
    Personaggio
    <select bind:value={characterId} {disabled} required>
      <option value="">Scegli un personaggio attivo</option>
      {#each characters as character (character.id)}
        <option value={character.id}>{character.name}</option>
      {/each}
    </select>
  </label>
{/if}

<style>
  label {
    display: grid;
    gap: .35rem;
    color: var(--muted);
    font-size: .9rem;
  }

  select {
    min-height: 2.75rem;
    width: 100%;
    padding: .5rem;
    border: 1px solid var(--border);
    border-radius: .45rem;
    background: #17141e;
    color: inherit;
    font: inherit;
  }

  select:focus-visible {
    outline: 2px solid #ffe4b9;
    outline-offset: 3px;
  }
</style>
