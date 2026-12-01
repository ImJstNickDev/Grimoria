<script lang="ts">
  import type { Snippet } from 'svelte';
  import { catalogName } from './api';
  import type { Ability, AbilityAssignment, CatalogOption, DerivedContribution, Evaluation } from './api';
  import { abilityLabels, abilityMethods } from './labels';
  import { abilityBreakdown, canAdjustPointBuy, pointBuyBudget, pointBuyCosts, pointBuySpent, standardArray } from './stats-steps';

  let {value, evaluation = null, options = [], onChange, disabled = false, pending = false, children}: {
    value: AbilityAssignment | null | undefined;
    evaluation?: Evaluation | null;
    options?: readonly CatalogOption[];
    onChange: (value: AbilityAssignment) => void;
    disabled?: boolean;
    pending?: boolean;
    children?: Snippet<[string | undefined]>;
  } = $props();

  const formId = $props.id();
  const tableId = `${formId}-scores`;
  const abilities = Object.keys(abilityLabels) as Ability[];
  const pointsSpent = $derived(value?.method === 'point-buy' ? pointBuySpent(value.scores) : 0);
  const remaining = $derived(pointBuyBudget - pointsSpent);
  const signed = (amount: number) => amount < 0 ? `−${Math.abs(amount)}` : `+${amount}`;
  const operations: Record<string, string> = {
    set: 'Valore impostato', multiply: 'Moltiplicatore', minimum: 'Minimo', maximum: 'Massimo',
    advantage: 'Vantaggio', disadvantage: 'Svantaggio',
  };

  function contributionLabel(contribution: DerivedContribution) {
    if (contribution.operation === 'add') return signed(contribution.amount);
    const operation = operations[contribution.operation] ?? contribution.description;
    if (contribution.operation === 'advantage' || contribution.operation === 'disadvantage') return operation;
    return `${operation} ${contribution.amount}`;
  }

  function chooseMethod(event: Event & {currentTarget: HTMLSelectElement}) {
    const method = event.currentTarget.value as AbilityAssignment['method'];
    const initial = method === 'point-buy' ? 8 : 0;
    onChange({method, scores: {str: initial, dex: initial, con: initial, int: initial, wis: initial, cha: initial}});
  }

  function chooseScore(ability: Ability, score: number) {
    if (!value) return;
    onChange({...value, scores: {...value.scores, [ability]: score}});
  }
</script>

<fieldset class="abilities" {disabled}>
  <legend class="sr-only">Punteggi di caratteristica</legend>
  <div class="campaign-form method">
    <label for={formId + '-method'}>Metodo per i punteggi</label>
    <select id={formId + '-method'} value={value?.method ?? ''} onchange={chooseMethod}>
      <option value="" disabled>Scegli il metodo</option>
      <option value="point-buy">{abilityMethods['point-buy']}</option>
      <option value="standard-array">{abilityMethods['standard-array']}</option>
      <option value="physical-rolls">{abilityMethods['physical-rolls']} · 4d6</option>
    </select>
  </div>

  {#if value}
    <div id={formId + '-rule'} class="rule">
      {#if value.method === 'point-buy'}
        <p class:over-budget={remaining < 0} class="budget" aria-live="polite">
          <strong>{pointsSpent} / {pointBuyBudget}</strong> punti spesi
          {#if remaining < 0} · Budget superato di {Math.abs(remaining)}{/if}
        </p>
      {:else if value.method === 'physical-rolls'}
        <p>Tira 4d6 per ogni caratteristica, scarta il dado più basso e inserisci la somma degli altri tre.</p>
      {:else}
        <p>Assegna 15, 14, 13, 12, 10 e 8 una volta ciascuno.</p>
      {/if}
    </div>
  {/if}

  {@render children?.(value ? tableId : undefined)}

  {#if value}
    <!-- svelte-ignore a11y_no_redundant_roles (The compact layout uses CSS grid to render the table.) -->
    <table id={tableId} class="ability-table" aria-label="Punteggi per caratteristica" aria-busy={pending} role="table">
      <thead>
        <tr>
          <th scope="col" role="columnheader">Caratteristica</th>
          <th scope="col" role="columnheader">Base</th>
          <th scope="col" role="columnheader">Aumenti</th>
          <th scope="col" role="columnheader">Totale</th>
          <th scope="col" role="columnheader">Modificatore</th>
        </tr>
      </thead>
      <!-- svelte-ignore a11y_no_redundant_roles (The compact layout uses CSS grid.) -->
      <tbody role="rowgroup">
        {#each abilities as key (key)}
          {@const score = value.scores[key]}
          {@const fieldId = formId + '-' + key}
          {@const row = abilityBreakdown(key, value, evaluation)}
          <!-- svelte-ignore a11y_no_redundant_roles (The compact layout uses CSS grid.) -->
          <tr role="row" class:has-increase={row.increases.length > 0}>
            <th scope="row" role="rowheader" class="ability-name">{abilityLabels[key]}</th>
            <td role="cell" class="score-base">
              <span class="measure" aria-hidden="true">Base</span>
              <div class="campaign-form">
                {#if value.method === 'point-buy'}
                  {@const cost = pointBuyCosts[score]}
                  {#if cost != null}
                    <div class="point-buy" aria-describedby={formId + '-rule'}>
                      <button type="button" class="shell-button" aria-label={'Diminuisci ' + abilityLabels[key]}
                        disabled={!canAdjustPointBuy(score, -1, remaining)} onclick={() => chooseScore(key, score - 1)}>−</button>
                      <span class="point-buy-value"><strong>{score}</strong><small>{cost} {cost === 1 ? 'punto' : 'punti'}</small></span>
                      <button type="button" class="shell-button" aria-label={'Aumenta ' + abilityLabels[key]}
                        disabled={!canAdjustPointBuy(score, 1, remaining)} onclick={() => chooseScore(key, score + 1)}>+</button>
                    </div>
                  {:else}
                    <button type="button" class="shell-button" onclick={() => chooseScore(key, 8)}>Imposta a 8</button>
                  {/if}
                {:else if value.method === 'standard-array'}
                  <label for={fieldId} class="sr-only">Base {abilityLabels[key]}</label>
                  <select id={fieldId} value={row.base ?? 0} aria-describedby={formId + '-rule'} onchange={(event) => chooseScore(key, Number(event.currentTarget.value))}>
                    <option value={0}>Scegli un valore</option>
                    {#each standardArray as points (points)}
                      <option value={points} disabled={points !== score && Object.values(value.scores).includes(points)}>{points}</option>
                    {/each}
                  </select>
                {:else}
                  {@const invalid = score !== 0 && row.base === null}
                  <label for={fieldId} class="sr-only">Base {abilityLabels[key]}</label>
                  <input id={fieldId} type="number" min="3" max="18" step="1" inputmode="numeric"
                    value={score || undefined} autocomplete="off" data-op-ignore
                    aria-invalid={invalid} aria-describedby={invalid ? formId + '-rule ' + fieldId + '-error' : formId + '-rule'}
                    oninput={(event) => {
                      const nextScore = event.currentTarget.valueAsNumber;
                      chooseScore(key, Number.isInteger(nextScore) && nextScore >= -2147483648 && nextScore <= 2147483647 ? nextScore : 0);
                    }} />
                  {#if invalid}<span id={fieldId + '-error'} class="ability-error">Inserisci un totale da 3 a 18.</span>{/if}
                {/if}
              </div>
            </td>
            <td role="cell" class="increases">
              <span class="measure" aria-hidden="true">Aumenti</span>
              {#if row.increases.length}
                <ul>
                  {#each row.increases as increase}
                    <li>
                      <strong>{contributionLabel(increase)}</strong>
                      {#if increase.source}<span>{catalogName(increase.source, options)}</span>{/if}
                    </li>
                  {/each}
                </ul>
              {:else}
                <span class="empty">—</span>
              {/if}
            </td>
            <td role="cell">
              <span class="measure" aria-hidden="true">Totale</span>
              <span class="total">{row.total ?? '—'}</span>
            </td>
            <td role="cell">
              <span class="measure" aria-hidden="true">Modificatore</span>
              <span class="modifier">{row.modifier == null ? '—' : signed(row.modifier)}</span>
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}
</fieldset>

<style>
  .abilities {
    display: grid;
    gap: .75rem;
    min-width: 0;
    margin: 0;
    padding: 0;
    border: 0;
    container: abilities / inline-size;
  }

  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  .method { max-width: 19rem; }
  .rule { color: var(--muted); font-size: .9rem; line-height: 1.4; }
  .rule p { margin: 0; }
  .budget { color: var(--gold); font-variant-numeric: tabular-nums; }
  .budget strong { font-size: 1.2em; }
  .budget.over-budget, .ability-error { color: #ffccd1; }
  .ability-error { font-size: .8rem; }

  .ability-table {
    width: 100%;
    border: 1px solid var(--border);
    border-spacing: 0;
    border-radius: .45rem;
    background: var(--raised);
    table-layout: fixed;
  }

  .ability-table :where(th, td) { padding: .5rem .75rem; text-align: left; vertical-align: middle; }
  .ability-table thead th { color: var(--muted); font-size: .82rem; font-weight: 600; }
  .ability-table thead th:first-child { width: 21%; }
  .ability-table thead th:nth-child(2) { width: 26%; }
  .ability-table thead th:nth-child(3) { width: 28%; }
  .ability-table thead th:last-child { width: 16%; }
  .ability-table tbody :where(td, th) { border-top: 1px solid var(--border); }
  .ability-table :where(th, td):nth-last-child(-n + 2) { text-align: center; }
  .ability-name { font: 1.35rem/1.1 var(--heading); overflow-wrap: anywhere; }
  .score-base .campaign-form { max-width: 10.25rem; }
  .score-base :where(select, input) { margin: 0; }
  .measure { display: none; color: var(--muted); font-size: .8rem; }

  .point-buy {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    gap: .35rem;
    align-items: center;
  }

  .point-buy button {
    min-width: 2.75rem;
    min-height: 2.75rem;
    padding: .4rem;
    border-color: var(--border);
    background: var(--bg);
    font-size: 1.25rem;
  }

  .point-buy button:hover:not(:disabled) { border-color: var(--gold); }
  .point-buy-value { display: grid; text-align: center; }
  .point-buy-value strong { font-size: 1.2rem; }
  .point-buy-value small { color: var(--muted); line-height: 1.2; white-space: nowrap; }

  .increases ul { display: grid; gap: .25rem; margin: 0; padding: 0; list-style: none; }
  .increases li { display: flex; flex-wrap: wrap; align-items: baseline; gap: .15rem .4rem; overflow-wrap: anywhere; font-size: .88rem; }
  .increases strong { color: var(--gold); }
  .empty { color: var(--muted); }
  .total, .modifier { font-variant-numeric: tabular-nums; font-size: 1.2rem; }
  .total { font-weight: 600; }
  .has-increase .total { color: var(--gold); }

  @container abilities (width < 36rem) {
    .ability-table, .ability-table tbody { display: grid; gap: .6rem; }
    .ability-table { border: 0; background: transparent; }
    .ability-table thead {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip-path: inset(50%);
      white-space: nowrap;
    }

    .ability-table tbody tr {
      display: grid;
      grid-template-columns: minmax(min-content, 1fr) minmax(0, 1fr);
      align-items: start;
      gap: .45rem 1rem;
      padding: .8rem;
      border: 1px solid var(--border);
      border-radius: .45rem;
      background: var(--raised);
    }

    .ability-table tbody :where(td, th) { padding: 0; border: 0; text-align: left; }
    .ability-name { grid-column: 1 / -1; }
    .measure { display: block; margin-block-end: .15rem; }
    .point-buy { gap: .25rem; }
    .point-buy-value small { font-size: .73rem; }
  }
</style>
