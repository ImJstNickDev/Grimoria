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
  <label>
    Visibilità
    <select data-asset-focus={focusPrefix + '-audience'} bind:value={audience} {disabled}>
      <option value="private">Solo Dungeon Master</option>
      <option value="campaign">Tutta la campagna</option>
      <option value="character" disabled={characters.length === 0 && audience !== 'character'}>Un personaggio</option>
    </select>
  </label>
  {#if audience === 'character'}
    <label>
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

  label {
    display: grid;
    gap: .35rem;
    min-width: 0;
    color: var(--muted);
    font-size: .86rem;
    font-weight: 600;
  }

  select {
    min-height: 2.75rem;
    min-width: 0;
    width: 100%;
    padding: .5rem .65rem;
    border: 1px solid var(--border);
    border-radius: .35rem;
    background: var(--bg);
    color: var(--ink);
    font: 1rem/1.4 var(--sans);
  }

  select:disabled {
    color: var(--muted);
    cursor: not-allowed;
  }

  select:focus-visible {
    outline: 2px solid var(--focus, var(--gold));
    outline-offset: 3px;
  }
</style>
