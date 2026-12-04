<script lang="ts">
  import { referenceKey } from '../../builder/api';
  import {validPreparation, type PreparationClass, type PreparationChange, type Resolution} from './model';
  let {classes, canResolve, busy, onResolve}: {
    classes:PreparationClass[]; canResolve:boolean; busy:boolean; onResolve?:(resolution:Resolution)=>void;
  } = $props();
  let edits = $state<Record<string,string[]>>({});
  let search = $state<Record<string,string>>({});
  const groups = $derived(classes.map(source => {
    const key = referenceKey(source.class);
    const fixed = new Set(source.alwaysPrepared.map(spell => referenceKey(spell.reference)));
    const previous = source.prepared.map(spell => referenceKey(spell.reference)).filter(id => !fixed.has(id));
    const selected = edits[key] ?? previous;
    const available = new Map([...source.prepared, ...source.candidates].map(spell => [referenceKey(spell.reference),spell]));
    const valid = selected.every(id => available.has(id) && !fixed.has(id))
      && validPreparation(previous,selected,source.capacity,source.limit);
    const modified = selected.length !== previous.length || previous.some(id => !selected.includes(id));
    const term = search[key]?.trim().toLocaleLowerCase('it');
    const spells = [...available].filter(([id,spell]) => !fixed.has(id) && (!term || spell.name.toLocaleLowerCase('it').includes(term)));
    return {key,source,selected,available,spells,valid,modified};
  }));
  const changes = $derived.by(() => {
    const next: PreparationChange[] = [];
    for (const group of groups) {
      if (!group.modified) continue;
      if (!group.valid) return null;
      next.push({class:group.source.class,prepared:group.selected.map(id => group.available.get(id)!.reference)});
    }
    return next.length ? next : null;
  });
</script>
{#each groups as group (group.key)}
  <fieldset disabled={busy}>
    <legend>{group.source.name}</legend>
    <p>{group.selected.length}/{group.source.capacity} preparati{#if group.source.limit != null} · Fino a {group.source.limit} sostituzioni{/if}</p>
    {#if group.source.alwaysPrepared.length}
      <p>Sempre preparati · {group.source.alwaysPrepared.map(spell => spell.name).join(', ')}</p>
    {/if}
    {#if canResolve}
      <label>Cerca incantesimo<input type="search" bind:value={search[group.key]} /></label>
      <div class="candidates">
        {#each group.spells as [id,spell] (id)}
          <label><input type="checkbox" checked={group.selected.includes(id)}
            onchange={event => edits[group.key] = event.currentTarget.checked ? [...group.selected,id] : group.selected.filter(entry => entry !== id)} />
            <span>{spell.name}</span><small>Liv. {spell.spellLevel}</small></label>
        {:else}<p>Nessun incantesimo corrispondente.</p>{/each}
      </div>
      {#if !group.valid}<p class="campaign-problem" role="status">Verifica il numero di incantesimi e il limite delle sostituzioni.</p>{/if}
    {:else if group.source.prepared.length}<p>{group.source.prepared.map(spell => spell.name).join(', ')}</p>{/if}
  </fieldset>
{/each}
{#if canResolve}
  <button type="button" class="campaign-primary" disabled={busy || !changes}
    onclick={() => changes && onResolve?.({kind:'prepareSpells',changes})}>Salva preparazione</button>
{/if}
<style>
  fieldset {border:0;min-width:0;padding:var(--space-2) 0}
  legend {font-weight:var(--weight-medium)}
  p {color:var(--muted);margin:var(--space-1) 0}
  label {display:flex;align-items:center;gap:var(--space-2);min-height:var(--control-min)}
  input[type='search'] {width:100%;min-width:0;border:1px solid var(--border-strong);color:var(--ink);background:var(--bg);padding:.5rem;border-radius:var(--radius-control)}
  .candidates {max-height:14rem;overflow:auto;overscroll-behavior:contain}
  .candidates label {border-block-end:1px solid var(--border)}
  small {margin-inline-start:auto;white-space:nowrap;color:var(--muted)}
</style>
