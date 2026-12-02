<script lang="ts">
  import { untrack } from 'svelte';
  import { damageTypeKeys, damageTypes, defenseKindKeys, defenseKinds, ruleModes } from './hp-model';
  import type { Defense, HitPointOperation, HitPointView, RuleMode } from './hp-model';

  let {snapshot, disabled, onSave}: {
    snapshot: HitPointView;
    disabled: boolean;
    onSave: (operation: HitPointOperation) => void;
  } = $props();
  const uid = $props.id();
  const modes = Object.keys(ruleModes) as RuleMode[];
  const types = ['all', ...damageTypeKeys.filter(type => type !== 'generic')] as Defense['type'][];
  const initial = untrack(() => snapshot);
  let mode = $state(initial.mode);
  let rows = $state((initial.defenses ?? []).map((defense, id) => ({...defense, id})));
  let nextRow = rows.length;
  const duplicates = $derived(rows.some((row, index) => rows.slice(0, index).some(previous =>
    previous.type === row.type && previous.kind === row.kind)));
  const free = $derived(types.flatMap(type => defenseKindKeys.map(kind => ({type, kind})))
    .find(({type, kind}) => !rows.some(row => row.type === type && row.kind === kind)));
  const changed = $derived(mode !== snapshot.mode || rows.length !== (snapshot.defenses?.length ?? 0) ||
    rows.some(({type, kind, applicability}) => !snapshot.defenses?.some(defense =>
      defense.type === type && defense.kind === kind && defense.applicability === applicability)));

  function add() {
    if (free) rows.push({id: nextRow++, ...free, applicability: 'always'});
  }

  function save(event: SubmitEvent) {
    event.preventDefault();
    if (disabled || duplicates || !changed) return;
    const defenses = rows.map(({type, kind, applicability}) => ({type, kind, applicability}));
    onSave({kind: 'configureRules', mode, defenses});
  }
</script>

<form onsubmit={save}>
  <fieldset class="rule-fields" {disabled}>
    <label class="rule-field" for={uid + '-mode'}>
      Modalità di calcolo
      <select id={uid + '-mode'} bind:value={mode}>
        {#each modes as option (option)}<option value={option}>{ruleModes[option]}</option>{/each}
      </select>
    </label>
    <p class="rule-help">{mode === 'manual' ? 'Il tavolo decide i valori finali.'
      : mode === 'assisted' ? 'Il server propone il danno e chi lo registra conferma.'
        : 'Il server applica le difese sempre valide al danno originale.'}</p>
    {#each rows as row, index (row.id)}
      <div class="defense-row">
        <label class="rule-field" for={uid + '-defense-' + row.id}>
          Difesa
          <select id={uid + '-defense-' + row.id} bind:value={row.kind}>
            {#each defenseKindKeys as value (value)}<option {value}>{defenseKinds[value]}</option>{/each}
          </select>
        </label>
        <label class="rule-field" for={uid + '-type-' + row.id}>
          Tipo di danno
          <select id={uid + '-type-' + row.id} bind:value={row.type}>
            {#each types as value (value)}<option {value}>{value === 'all' ? 'Tutti i tipi' : damageTypes[value]}</option>{/each}
          </select>
        </label>
        <label class="rule-field" for={uid + '-applicability-' + row.id}>
          Si applica
          <select id={uid + '-applicability-' + row.id} bind:value={row.applicability}>
            <option value="always">Sempre</option>
            <option value="table">Decide il tavolo</option>
          </select>
        </label>
        <button class="shell-button shell-plain" type="button" onclick={() => rows.splice(index, 1)}
          aria-label={'Rimuovi difesa ' + (index + 1)}>Rimuovi</button>
      </div>
    {/each}
    {#if duplicates}<p class="rule-problem" role="alert">Usa una sola difesa dello stesso genere per tipo di danno.</p>{/if}
    <div class="rule-actions">
      <button class="shell-button shell-plain" type="button" onclick={add} disabled={!free}>Aggiungi difesa</button>
      <button class="shell-button shell-primary" type="submit" disabled={duplicates || !changed}>Salva impostazioni</button>
    </div>
  </fieldset>
</form>

<style>
  .rule-fields { min-inline-size: 0; display: grid; justify-items: start; gap: var(--space-2); border: 0; padding: 0; margin: 0; }
  .rule-field { display: grid; min-inline-size: 0; gap: var(--space-1); font-size: var(--label-size); }
  select { min-inline-size: 0; min-block-size: var(--control-min); border: 1px solid var(--border-strong); border-radius: var(--radius-control); padding: var(--space-1) var(--space-2); background: var(--bg); color: var(--ink); font: inherit; }
  .rule-help, .rule-problem { margin: 0; color: var(--muted); font-size: var(--label-size); }
  .rule-problem { color: var(--error); }
  .defense-row { inline-size: 100%; display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 8.5rem), 1fr)); gap: var(--space-2); align-items: end; border-block-start: 1px solid var(--border); padding-block-start: var(--space-2); }
  .rule-actions { display: flex; flex-wrap: wrap; gap: var(--space-2); }
</style>
