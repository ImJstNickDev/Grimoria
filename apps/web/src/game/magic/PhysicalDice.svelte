<script lang="ts">
  import type { PhysicalDie } from './api';

  let {sides = 20, count, dice = $bindable<PhysicalDie[]>([]), enabled = $bindable(false), missed = $bindable(false),
    mayMiss = false, busy = false}: {
    sides?: number; count?: number; dice?: PhysicalDie[]; enabled?: boolean; missed?: boolean; mayMiss?: boolean; busy?: boolean;
  } = $props();
  const faces = [4, 6, 8, 10, 12, 20, 100];

  function toggle() {
    enabled = !enabled;
    if (enabled && !dice.length) dice = Array.from({length: count ?? 1}, () => ({sides, value:0}));
  }
</script>

<details class="physical-dice">
  <summary>{count == null ? 'Dadi fisici per la metamagia' : 'Singoli dadi fisici'}</summary>
  <label class="dice-check"><input type="checkbox" checked={enabled} disabled={busy} onchange={toggle} />
    Registra i singoli dadi.</label>
  {#if enabled}
    {#each dice as die, index (index)}
      <div class="die">
        {#if count == null}<label>Dado {index + 1}
          <select aria-label={'Tipo di dado ' + (index + 1)} bind:value={die.sides} disabled={busy}>
            {#each faces as size (size)}<option value={size}>d{size}</option>{/each}
          </select>
        </label>{/if}
        <label>{count == null ? 'Valore' : `Dado ${index + 1} · d${sides}`}
          <input type="number" aria-label={'Valore del dado ' + (index + 1)} min="1" max={die.sides} step="1"
            inputmode="numeric" value={die.value || ''} disabled={busy}
            oninput={event => { die.value = event.currentTarget.valueAsNumber || 0; }} />
        </label>
        {#if count == null}<button type="button" class="shell-button shell-plain" aria-label={'Rimuovi dado ' + (index + 1)}
          disabled={busy || dice.length === 1} onclick={() => { dice = dice.filter((_, position) => position !== index); }}>Rimuovi</button>{/if}
      </div>
    {/each}
    {#if count == null}<button type="button" class="shell-button shell-plain" disabled={busy || dice.length >= 100}
      onclick={() => { dice = [...dice, {sides, value:0}]; }}>Aggiungi dado</button>{/if}
    {#if mayMiss}
      <label class="dice-check"><input type="checkbox" bind:checked={missed} disabled={busy} />
        Il tiro dichiarato ha mancato il bersaglio.</label>
    {/if}
  {/if}
</details>

<style>
  summary{cursor:pointer;color:var(--accent);font-size:var(--label-size)}
  .dice-check{display:flex;align-items:flex-start;gap:.45rem;margin:.5rem 0;font-size:var(--label-size)}
  .die{display:grid;grid-template-columns:repeat(2,minmax(0,1fr)) auto;gap:.35rem;align-items:end;margin:.45rem 0}
  .die label{display:grid;gap:.18rem;font-size:var(--caption-size)}
  .die :is(select,input){width:100%;min-width:0;min-height:var(--control-min)}
</style>
