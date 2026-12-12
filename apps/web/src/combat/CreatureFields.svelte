<script lang="ts">
  import { creatureKinds, defaultVisibility, visibilityLabels, type CreatureSeed } from './model';
  import type { Person } from '../campaigns/api';
  let { seed = $bindable(), people, disabled = false, reinforcement = false }: {
    seed: CreatureSeed; people: Person[]; disabled?: boolean; reinforcement?: boolean;
  } = $props();
  const controllerCandidates = $derived(people.filter(person => person.role === 'player' && person.activeCharacterId));
  const companion = $derived(seed.kind === 'ally' || seed.kind === 'summon' || seed.kind === 'familiar');
  function resetCreatorBinding() {
    if (seed.creatorBinding) seed.creatorBinding = false;
  }
</script>

<fieldset class="cb-fieldset cb-fields" {disabled}>
  <legend class="cb-sr-only">Dati della creatura</legend>
  <label class="shell-field cb-span cb-name">Nome <input required maxlength="140" bind:value={seed.name} /></label>
  <label class="shell-field">Ruolo
    <select bind:value={seed.kind} onchange={resetCreatorBinding}>
      {#each Object.entries(creatureKinds) as [kind, label]}<option value={kind}>{label}</option>{/each}
    </select>
  </label>
  <label class="shell-field">Esemplari
    <input required type="number" inputmode="numeric" min="1" max="100" bind:value={seed.quantity} />
  </label>
  <label class="shell-field">PF iniziali
    <input required type="number" inputmode="numeric" min="1" max="1000000" bind:value={seed.maxHp} />
    {#if seed.reference && seed.maxHp === undefined}<small class="shell-hint">Indica i PF iniziali della creatura.</small>{/if}
  </label>
  <label class="shell-field">Classe Armatura
    <input type="number" inputmode="numeric" min="0" max="1000" bind:value={seed.armorClass} />
  </label>
  <label class="shell-field">Velocità di cammino (piedi)
    <input type="number" inputmode="numeric" min="0" max="10000"
      placeholder={seed.reference ? 'Dal profilo' : undefined} bind:value={seed.speedFeet} />
  </label>
  <label class="shell-field">Gruppo di iniziativa
    <input maxlength="100" placeholder="Turno individuale" bind:value={seed.group} disabled={disabled || seed.sharedTurn} />
  </label>
  {#if companion}
    <label class="shell-field">Controllore
      <select bind:value={seed.controller} onchange={() => { resetCreatorBinding(); if (!seed.controller) seed.sharedTurn = false; }}>
        <option value={undefined}>Il Dungeon Master</option>
        {#each controllerCandidates as person (person.accountId)}
          <option value={person.activeCharacterId}>{person.characterName ?? person.displayName}</option>
        {/each}
      </select>
    </label>
    {#if seed.controller}
      <label class="cb-check cb-span"><input type="checkbox" bind:checked={seed.sharedTurn}
        onchange={() => { if (seed.sharedTurn) seed.group = ''; }} /> Condivide il turno del controllore</label>
      {#if seed.creatorBinding !== undefined}
        <label class="cb-check cb-span"><input type="checkbox" bind:checked={seed.creatorBinding} /> Il controllore ha creato questo compagno</label>
      {/if}
    {/if}
  {/if}
  <label class="shell-field cb-span">Note private <textarea rows="2" maxlength="8000" bind:value={seed.notes}></textarea></label>
  {#if seed.reference}<p class="shell-hint cb-span cb-source-note">Voce del Compendium · revisione {seed.reference.revision}</p>{/if}
  <details class="cb-span">
    <summary>Visibilità per il gruppo</summary>
    {#if reinforcement}<p class="shell-hint">I rinforzi restano riservati finché il Dungeon Master pubblica l’identità.</p>{/if}
    <div class="cb-check-list">
      {#each Object.entries(visibilityLabels) as [key, label] (key)}
        {@const field = key as keyof typeof visibilityLabels}
        <label class="cb-check"><input type="checkbox" checked={(seed.visibility ?? defaultVisibility)[field]}
          onchange={({ currentTarget }) => { seed.visibility = { ...(seed.visibility ?? defaultVisibility), [field]: currentTarget.checked }; }} />
          {label}
        </label>
      {/each}
    </div>
  </details>
</fieldset>


<style>
  .cb-source-note { margin: 0; }
</style>
