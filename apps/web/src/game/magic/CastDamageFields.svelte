<script lang="ts">
  import { untrack } from 'svelte';
  import { damageTypes } from '../hp-model';
  import type { CastDamageComponent, DamageRoll, PhysicalDie } from './api';
  import { castRoll } from './presentation';
  import PhysicalDice from './PhysicalDice.svelte';

  let {profile, busy, results = $bindable()}: {
    profile: DamageRoll[]; busy: boolean; results?: CastDamageComponent[];
  } = $props();
  type Draft = {type?: CastDamageComponent['type']; total?: number; dice: PhysicalDie[]; includeDice: boolean};
  let parts = $state<Draft[]>(untrack(() => profile.map(roll => ({
    type: roll.types.length === 1 ? roll.types[0] : undefined, dice: [], includeDice: false,
  }))));

  $effect(() => {
    const recorded: CastDamageComponent[] = [];
    for (const [index, roll] of profile.entries()) {
      const {type, total, dice, includeDice} = parts[index];
      if (!type || !roll.types.includes(type) || typeof total !== 'number' || !Number.isInteger(total)
        || total < roll.count + roll.bonus || total > roll.count * roll.sides + roll.bonus
        || includeDice && (dice.length !== roll.count || dice.some(die => !Number.isInteger(die.value)
          || die.value < 1 || die.value > roll.sides)
          || dice.reduce((sum, die) => sum + die.value, roll.bonus) !== total)) {
        results = undefined;
        return;
      }
      recorded.push({type, total, ...(includeDice ? {dice: dice.map(die => ({...die}))} : {})});
    }
    results = recorded;
  });
</script>

{#each profile as roll, index (index)}
  <fieldset class="damage-component">
    <legend>{roll.types.map(type => damageTypes[type]).join(' / ')} · {castRoll({...roll, kind: 'damage'})}</legend>
    {#if roll.types.length > 1}
      <label>Tipo di danno
        <select bind:value={parts[index].type} disabled={busy}>
          <option value={undefined}>Scegli il tipo</option>
          {#each roll.types as type (type)}<option value={type}>{damageTypes[type]}</option>{/each}
        </select>
      </label>
    {/if}
    <label>Totale fisico
      <input type="number" step="1" inputmode="numeric" min={roll.count + roll.bonus}
        max={roll.count * roll.sides + roll.bonus} bind:value={parts[index].total} disabled={busy} />
    </label>
    <PhysicalDice sides={roll.sides} count={roll.count} bind:dice={parts[index].dice}
      bind:enabled={parts[index].includeDice} {busy} />
  </fieldset>
{/each}

<style>
  .damage-component{min-width:0;margin:0;padding:.5rem .7rem;display:grid;gap:.45rem;border:1px solid var(--border)}
  legend{font-size:var(--label-size);padding:0 .25rem}
  label{display:grid;gap:.18rem;font-size:var(--label-size)}
  :is(select,input){width:100%;min-width:0;min-height:var(--control-min)}
</style>
