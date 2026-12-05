<script lang="ts">
  import { referenceKey } from '../../builder/api';
  import { magicPoints, resultKinds } from './presentation';
  import type { CastResultEntry, PostRollOption } from './api';

  let {entries, options, busy, onApply}: {
    entries: CastResultEntry[]; options: PostRollOption[]; busy: boolean;
    onApply: (resultIndex: number, option: PostRollOption, dice: {index: number; value: number}[], final: boolean) => void;
  } = $props();

  let entryIndex = $state('');
  let optionKey = $state('');
  let replacements = $state<Record<number, number | undefined>>({});
  let complete = $state(false);
  const supported = $derived(entries.flatMap((entry, index) => {
    if (entry.reroll || !entry.dice?.length) return [];
    const choices = options.filter(option => option.kind === 'empowered' ? entry.kind === 'damage' :
      entry.kind === 'attackTotal' && entry.missed && entry.dice?.some(die => die.sides === 20));
    return choices.length ? [{entry,index,choices}] : [];
  }));
  const current = $derived(supported.find(item => String(item.index) === entryIndex) ?? supported[0]);
  const option = $derived(current?.choices.find(item => referenceKey(item.reference) === optionKey) ?? current?.choices[0]);
  const dice = $derived((current?.entry.dice ?? []).flatMap((die, index) =>
    option?.kind === 'seeking' && die.sides !== 20 ? [] : [{die,index}]));
  const proposed = $derived(dice.flatMap(({index}) => replacements[index] == null ? [] : [{index,value:replacements[index]!}]));
  const limit = $derived(option?.kind === 'seeking' ? 1 : option?.charismaLimit ?? 0);
  const valid = $derived(proposed.length > 0 && proposed.length <= limit && proposed.every(({index,value}) =>
    Number.isInteger(value) && value >= 1 && value <= (current?.entry.dice?.[index].sides ?? 0)));

  function apply() {
    if (!busy && current && option && valid) onApply(current.index, option, proposed, complete);
  }
</script>

{#if supported.length && current && option}
  <details class="reroll">
    <summary>Metamagia dopo il tiro</summary>
    {#if supported.length > 1}
      <label>Risultato da modificare
        <select aria-label="Risultato da modificare" value={String(current.index)} disabled={busy}
          onchange={event => { entryIndex = event.currentTarget.value; optionKey = ''; replacements = {}; }}>
          {#each supported as row (row.index)}
            <option value={String(row.index)}>#{row.index + 1} · {row.entry.kind ? resultKinds[row.entry.kind] : 'Risultato'} · {row.entry.total}</option>
          {/each}
        </select>
      </label>
    {/if}
    {#if current.choices.length > 1}
      <label>Metamagia
        <select aria-label="Metamagia dopo il tiro" value={referenceKey(option.reference)} disabled={busy}
          onchange={event => { optionKey = event.currentTarget.value; replacements = {}; }}>
          {#each current.choices as choice (referenceKey(choice.reference))}
            <option value={referenceKey(choice.reference)}>{choice.name} · {magicPoints(choice.points)}</option>
          {/each}
        </select>
      </label>
    {:else}<p><strong>{option.name}</strong> · {magicPoints(option.points)}</p>{/if}
    <p>Ritira fisicamente fino a {limit} {limit === 1 ? 'dado' : 'dadi'} e registra {limit === 1 ? 'il nuovo valore' : 'i nuovi valori'}.</p>
    <div class="faces">
      {#each dice as {die,index} (index)}
        <label>d{die.sides} · {die.value}
          <input type="number" aria-label={'Nuovo valore del dado ' + (index + 1)} min="1" max={die.sides} step="1"
            bind:value={replacements[index]} disabled={busy} />
        </label>
      {/each}
    </div>
    <label class="complete"><input type="checkbox" bind:checked={complete} disabled={busy} /> Concludi la risoluzione.</label>
    <button type="button" class="shell-button" disabled={busy || !valid} onclick={apply}>Registra il nuovo tiro</button>
  </details>
{/if}

<style>
  .reroll{border-block-end:1px solid var(--border);padding:.38rem 0 .58rem}
  summary{cursor:pointer;color:var(--accent);font-size:var(--label-size)}
  p{margin:.46rem 0;color:var(--muted);font-size:var(--label-size)}
  label{display:grid;gap:.2rem;font-size:var(--label-size);padding:.25rem 0}
  :is(select,input[type="number"]){width:100%;min-width:0;min-height:var(--control-min)}
  .faces{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(6rem,100%),1fr));gap:.3rem}
  .complete{display:flex;align-items:flex-start;gap:.45rem;margin:.28rem 0}
</style>
