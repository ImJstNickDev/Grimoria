<script lang="ts">
  import { onDestroy, tick, untrack } from 'svelte';
  import { latestRequest } from '../campaigns/view';
  import Icon from '../ui/Icon.svelte';
  import { hitPointError } from './hp-api';
  import HitPointRules from './HitPointRules.svelte';
  import { damageDraft, damageTypeKeys, damageTypes, defenseKinds, hpInteger, maxHitPoints, prepareHitPointOperation, previewMatches, ruleModes } from './hp-model';
  import type { DamageBasis, DamageDraftPart, HitPointOperation, HitPointPreview, HitPointView, PreparedOperation } from './hp-model';

  type Action = 'setCurrent' | 'damage' | 'heal' | 'grantTemporary' | 'setMaximum' | 'setTemporary' | 'configureRules';
  type Row = DamageDraftPart & {id: number};
  let {snapshot, disabled, problem, preview, submit, administrativeOnly = false}: {
    snapshot: HitPointView;
    administrativeOnly?: boolean;
    disabled: boolean;
    problem: string;
    preview: (operation: PreparedOperation, signal: AbortSignal) => Promise<HitPointPreview>;
    submit: (operation: PreparedOperation) => Promise<void>;
  } = $props();
  const actions: {kind: Action; label: string; permission: keyof HitPointView['capabilities']}[] = [
    {kind: 'damage', label: 'Danno', permission: 'applyDamage'},
    {kind: 'heal', label: 'Cura', permission: 'applyHealing'},
    {kind: 'grantTemporary', label: 'Concedi PF temporanei', permission: 'grantTemporary'},
    {kind: 'setCurrent', label: 'Correggi PF correnti', permission: 'editCurrent'},
    {kind: 'setMaximum', label: 'Correggi PF massimi', permission: 'editMaximum'},
    {kind: 'setTemporary', label: 'Correggi PF temporanei', permission: 'editTemporary'},
    {kind: 'configureRules', label: 'Calcolo e difese', permission: 'configureRules'},
  ];
  const allowed = $derived(actions.filter(action => snapshot.capabilities[action.permission] &&
    (!administrativeOnly || !['damage', 'heal', 'grantTemporary'].includes(action.kind))));
  const uid = $props.id();
  const previews = latestRequest();
  let selection = $state<Action>(untrack(() => administrativeOnly ? 'setCurrent' : 'damage'));
  let action = $derived(allowed.some(({kind}) => kind === selection) ? selection : allowed[0]?.kind);
  let selectedBasis = $state<DamageBasis>();
  let basis = $derived(selectedBasis ?? (snapshot.mode === 'manual' ? 'final' : 'original'));
  let override = $state(false);
  let amount = $state<number | undefined>();
  let replace = $state(false);
  let nextRow = 1;
  let rows = $state<Row[]>([{id: 0, type: 'generic'}]);
  let previewProblem = $state('');
  let preparing = $state(false);
  let accepted = $state.raw<{input: PreparedOperation; result: HitPointPreview} | null>(null);
  let previewPanel = $state<HTMLDivElement>();
  const needsPreview = $derived(action === 'damage' || action === 'grantTemporary' || action === 'setMaximum' || action === 'setCurrent');
  const operation = $derived.by((): HitPointOperation | null => {
    if (action === 'damage') {
      if (basis === 'original' && snapshot.mode === 'manual' && !override) return null;
      return damageDraft(basis, rows, basis === 'original' && override && snapshot.capabilities.overrideDamage);
    }
    if (!hpInteger(amount, action === 'setTemporary' || action === 'setCurrent' ? 0 : 1)) return null;
    switch (action) {
      case 'heal': return {kind: action, amount};
      case 'grantTemporary': return {kind: action, amount, replace};
      case 'setCurrent': return amount === snapshot.hitPoints.current || amount > snapshot.hitPoints.maximum ? null : {kind: action, current: amount};
      case 'setMaximum': return amount === snapshot.hitPoints.maximum ? null : {kind: action, maximum: amount};
      case 'setTemporary': return amount === snapshot.hitPoints.temporary ? null : {kind: action, temporary: amount};
      default: return null;
    }
  });

  const prepared = $derived(accepted?.result.resolution && previewMatches(accepted.input, snapshot, operation)
    ? accepted.result : null);

  onDestroy(previews.cancel);

  function clearPreview() {
    previews.cancel();
    preparing = false;
    accepted = null;
    previewProblem = '';
  }

  function selectAction(event: Event) {
    if (!(event.currentTarget instanceof HTMLSelectElement)) return;
    selection = event.currentTarget.value as Action;
    amount = selection === 'setCurrent' ? snapshot.hitPoints.current : selection === 'setMaximum' ? snapshot.hitPoints.maximum
      : selection === 'setTemporary' ? snapshot.hitPoints.temporary : undefined;
    replace = false;
    clearPreview();
  }

  function remainingTypes(id: number) {
    return damageTypeKeys.filter(type => !rows.some(row => row.id !== id && row.type === type));
  }

  function addRow() {
    const type = remainingTypes(-1)[0];
    if (type) rows.push({id: nextRow++, type});
    clearPreview();
  }

  function removeRow(index: number) {
    rows.splice(index, 1);
    clearPreview();
  }

  function switchOverride(event: Event) {
    if (!(event.currentTarget instanceof HTMLInputElement)) return;
    if (event.currentTarget.checked && prepared?.resolution) {
      for (const [index, row] of rows.entries()) row.finalAmount = prepared.resolution.parts[index]?.finalAmount;
    }
    override = event.currentTarget.checked;
    clearPreview();
  }

  async function resolve() {
    if (disabled || preparing || !operation) return;
    const request = previews.begin();
    const input = prepareHitPointOperation(snapshot, operation);
    preparing = true;
    previewProblem = '';
    try {
      const result = await preview(input, request.signal);
      if (request.current() && result.revision === input.revision) {
        accepted = {input, result};
        await tick();
        if (request.current() && previewPanel?.isConnected) {
          previewPanel.focus({preventScroll: true});
          previewPanel.scrollIntoView({block: 'nearest'});
        }
      }
    } catch (error) {
      if (request.current()) previewProblem = hitPointError(error, 'Impossibile calcolare l’anteprima.');
    } finally {
      if (request.current()) preparing = false;
    }
  }

  function apply(event: SubmitEvent) {
    event.preventDefault();
    if (!operation || disabled || preparing) return;
    if (needsPreview && !prepared) {
      void resolve();
      return;
    }
    const command = operation.kind === 'damage' && prepared?.requiresConfirmation
      ? {...operation, confirmAssisted: true} : operation;
    clearPreview();
    void submit(prepareHitPointOperation(snapshot, command));
  }

  function saveRules(operation: HitPointOperation) {
    if (!disabled) void submit(prepareHitPointOperation(snapshot, operation));
  }
</script>

{#if problem}<p class="hp-problem" role="alert">{problem}</p>{/if}
{#if allowed.length > 1}
  <label class="hp-field hp-action" for={uid + '-action'}>
    Operazione
    <select id={uid + '-action'} value={action} onchange={selectAction} {disabled}>
      {#each allowed as option (option.kind)}<option value={option.kind}>{option.label}</option>{/each}
    </select>
  </label>
{/if}
{#if action === 'configureRules'}
  <HitPointRules {snapshot} {disabled} onSave={saveRules} />
{:else if action}
  <form onsubmit={apply}>
    <fieldset class="hp-fields" {disabled}>
      {#if action === 'damage'}
        <p class="hp-mode">Calcolo del danno <strong>{ruleModes[snapshot.mode]}</strong></p>
        {#if snapshot.mode !== 'manual' || snapshot.capabilities.overrideDamage}
          <fieldset class="hp-options">
            <legend>Quantità del danno</legend>
            <label><input type="radio" name={uid + '-basis'} value="original" checked={basis === 'original'}
              onchange={() => {selectedBasis = 'original'; clearPreview();}} /> Originale</label>
            <label><input type="radio" name={uid + '-basis'} value="final" checked={basis === 'final'}
              onchange={() => {selectedBasis = 'final'; override = false; clearPreview();}} /> Finale</label>
          </fieldset>
        {/if}
        <p class="hp-help">{basis === 'final' ? 'Inserisci i danni già calcolati al tavolo.'
          : override ? 'Conserva i danni originali e inserisci i valori finali decisi al tavolo.'
            : 'Inserisci i danni prima delle difese. Il calcolo usa le difese applicabili.'}</p>
        {#if basis === 'original' && snapshot.capabilities.overrideDamage}
          <label class="hp-check"><input type="checkbox" checked={override} onchange={switchOverride} /> Decidi i valori finali</label>
        {/if}
        {#if basis === 'original' && snapshot.mode === 'manual' && !override}
          <p class="hp-help">Per conservare il danno originale, indica anche il valore finale per ogni tipo.</p>
        {/if}
        {#each rows as row, index (row.id)}
          <div class="hp-damage-row">
            <label class="hp-field" for={uid + '-amount-' + row.id}>
              Quantità <span class="hp-a11y">{index + 1}</span>
              <input id={uid + '-amount-' + row.id} type="number" min="0" max={maxHitPoints} step="1" inputmode="numeric"
                bind:value={row.amount} oninput={clearPreview} required />
            </label>
            <label class="hp-field" for={uid + '-type-' + row.id}>
              Tipo di danno <span class="hp-a11y">{index + 1}</span>
              <select id={uid + '-type-' + row.id} bind:value={row.type} onchange={clearPreview}>
                {#each remainingTypes(row.id) as type (type)}<option value={type}>{damageTypes[type]}</option>{/each}
              </select>
            </label>
            {#if rows.length > 1}
              <button type="button" class="shell-button shell-plain hp-remove" onclick={() => removeRow(index)}
                aria-label={'Rimuovi tipo di danno ' + (index + 1)}><Icon name="x" size={18} /></button>
            {/if}
            {#if override && basis === 'original' && snapshot.capabilities.overrideDamage}
              <label class="hp-field hp-override" for={uid + '-final-' + row.id}>
                Finale <span class="hp-a11y">{index + 1}</span>
                <input id={uid + '-final-' + row.id} type="number" min="0" max={maxHitPoints} step="1" inputmode="numeric"
                  bind:value={row.finalAmount} oninput={clearPreview} required />
              </label>
            {/if}
          </div>
        {/each}
        {#if rows.length < damageTypeKeys.length}
          <button type="button" class="shell-button shell-plain" onclick={addRow}>Aggiungi tipo di danno</button>
        {/if}
      {:else if action === 'setCurrent'}
        <label class="hp-field hp-amount" for={uid + '-amount'}>Correzione PF correnti
          <input id={uid + '-amount'} type="range" min="0" max={snapshot.hitPoints.maximum}
            step="1" value={amount ?? snapshot.hitPoints.current} aria-valuetext={`${amount ?? snapshot.hitPoints.current} PF`}
            oninput={event => { amount = event.currentTarget.valueAsNumber; clearPreview(); }} />
        </label>
        <output for={uid + '-amount'}>{amount ?? snapshot.hitPoints.current} PF</output>
      {:else}
        <label class="hp-field hp-amount" for={uid + '-amount'}>
          {action === 'setMaximum' ? 'PF massimi' : action === 'setTemporary' ? 'PF temporanei' : 'Quantità'}
          <input id={uid + '-amount'} type="number" min={action === 'setTemporary' ? 0 : 1} max={maxHitPoints}
            step="1" inputmode="numeric" bind:value={amount} oninput={clearPreview} required />
        </label>
        {#if action === 'grantTemporary' && snapshot.hitPoints.temporary > 0}
          <label class="hp-check"><input type="checkbox" bind:checked={replace} onchange={clearPreview} /> Sostituisci i {snapshot.hitPoints.temporary} PF temporanei attuali</label>
          {#if !replace}<p class="hp-help">Restano i PF temporanei attuali.</p>{/if}
        {/if}
      {/if}
      {#if previewProblem}<p class="hp-problem" role="alert">{previewProblem}</p>{/if}
      {#if prepared?.resolution}
        {@const result = prepared.resolution}
        <div class="hp-preview" bind:this={previewPanel} tabindex="-1" role="group" aria-labelledby={uid + '-preview'}>
          <strong id={uid + '-preview'}>Risultato previsto</strong>
          {#if result.parts.length}
            <ul>
              {#each result.parts as part, index (`${index}-${part.damageType}`)}
                <li>
                  {damageTypes[part.damageType ?? 'generic']} <span class="hp-number">
                    {#if part.originalAmount !== null}{part.originalAmount} → {/if}{part.finalAmount}
                  </span>
                  {#if part.appliedDefenses.length}<span> · {part.appliedDefenses.map(kind => defenseKinds[kind]).join(', ')}</span>{/if}
                </li>
              {/each}
            </ul>
            <p>Danno totale <strong class="hp-number">{result.totalDamage}</strong></p>
          {/if}
          <p>PF <strong class="hp-number">{result.before.current} → {result.after.current}</strong> / {result.after.maximum}</p>
          {#if result.before.maximum !== result.after.maximum}
            <p>PF massimi <strong class="hp-number">{result.before.maximum} → {result.after.maximum}</strong></p>
          {/if}
          <p>PF temporanei <strong class="hp-number">{result.before.temporary} → {result.after.temporary}</strong></p>
          {#if result.absorbedTemporary}<p>{result.absorbedTemporary} danni assorbiti dai PF temporanei</p>{/if}
          {#if result.excessDamage}<p>{result.excessDamage} danni eccedenti</p>{/if}
        </div>
      {/if}
      <div class="hp-actions">
        <button type="submit" class="shell-button shell-primary" disabled={!operation || preparing}>
          {preparing ? 'Calcolo in corso…' : needsPreview && !prepared ? 'Calcola anteprima'
            : prepared?.requiresConfirmation ? 'Conferma suggerimento' : 'Applica'}
        </button>
      </div>
    </fieldset>
  </form>
{/if}

<style>
  form, .hp-field, .hp-fields { min-inline-size: 0; }
  .hp-fields { display: grid; justify-items: start; gap: var(--space-2); border: 0; padding: 0; margin: 0; }
  .hp-field { display: grid; gap: var(--space-1); font-size: var(--label-size); }
  .hp-action { margin-block-end: var(--space-2); }
  .hp-amount { inline-size: min(100%, 12rem); }
  .hp-amount input[type='range'] { min-block-size: var(--control-min); margin: 0; accent-color: var(--accent); }
  input:not([type='checkbox'], [type='radio']), select { inline-size: 100%; box-sizing: border-box; min-block-size: var(--control-min); border: 1px solid var(--border-strong); border-radius: var(--radius-control); padding: var(--space-1) var(--space-2); background: var(--bg); color: var(--ink); font: inherit; }
  .hp-options { display: flex; flex-wrap: wrap; gap: 0 var(--space-3); padding: 0; border: 0; margin: 0; font-size: var(--label-size); }
  .hp-options label, .hp-check { display: flex; align-items: center; gap: var(--space-1); min-block-size: var(--control-min); }
  input[type='checkbox'], input[type='radio'] { accent-color: var(--accent); }
  .hp-damage-row { box-sizing: border-box; inline-size: 100%; display: grid; grid-template-columns: minmax(4rem, 1fr) minmax(0, 2fr) var(--control-min); gap: var(--space-1) var(--space-2); align-items: end; }
  .hp-remove { inline-size: var(--control-min); padding-inline: 0; grid-column: 3; }
  .hp-override { grid-column: 1; }
  .hp-mode, .hp-help, .hp-problem, .hp-preview p { margin: 0; font-size: var(--label-size); }
  .hp-help { color: var(--muted); }
  .hp-problem { color: var(--error); }
  .hp-preview { inline-size: 100%; box-sizing: border-box; border-block: 1px solid var(--border); padding-block: var(--space-2); display: grid; gap: var(--space-1); }
  .hp-preview ul { margin: 0; padding-inline-start: var(--space-5); font-size: var(--label-size); }
  .hp-actions { position: sticky; inset-block-end: 0; justify-self: stretch; background: var(--surface); }
  .hp-number { font-variant-numeric: var(--numeric); }
  .hp-a11y { position: absolute; inline-size: 1px; block-size: 1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
</style>
