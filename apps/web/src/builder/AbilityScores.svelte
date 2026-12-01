<script lang="ts">
  import type { BuildInput } from './api';
  import { abilityLabels, abilityMethods } from './labels';

  type Scores = NonNullable<BuildInput['abilities']>;
  type Ability = keyof Scores['scores'];

  let { value, onChange, disabled = false }: {
    value: BuildInput['abilities'];
    onChange: (value: Scores) => void;
    disabled?: boolean;
  } = $props();

  const formId = $props.id();
  const abilities = Object.keys(abilityLabels) as Ability[];
  const costs: Record<number, number> = {8: 0, 9: 1, 10: 2, 11: 3, 12: 4, 13: 5, 14: 7, 15: 9};
  const standardArray = [15, 14, 13, 12, 10, 8];
  const budget = 27;
  const pointsSpent = $derived(abilities.reduce((total, ability) => total + (costs[value?.scores[ability] ?? 8] ?? 0), 0));
  const remaining = $derived(budget - pointsSpent);

  function chooseMethod(event: Event & {currentTarget: HTMLSelectElement}) {
    const method = event.currentTarget.value as Scores['method'];
    const initial = method === 'point-buy' ? 8 : 0;
    onChange({method, scores: {str: initial, dex: initial, con: initial, int: initial, wis: initial, cha: initial}});
  }

  function chooseScore(ability: Ability, score: number) {
    if (!value) return;
    onChange({...value, scores: {...value.scores, [ability]: score}});
  }
</script>

<fieldset class="abilities" {disabled}>
  <legend>Caratteristiche</legend>
  <div class="campaign-form method">
    <label for={formId + '-method'}>Metodo per i punteggi</label>
    <select id={formId + '-method'} value={value?.method ?? ''} onchange={chooseMethod}>
      <option value="" disabled>Scegli il metodo</option>
      <option value="point-buy">{abilityMethods['point-buy']}</option>
      <option value="physical-rolls">{abilityMethods['physical-rolls']} · 4d6</option>
      <option value="standard-array">{abilityMethods['standard-array']}</option>
    </select>
  </div>

  {#if value}
    <div id={formId + '-rule'} class="rule">
      {#if value.method === 'point-buy'}
        <p>Distribuisci fino a 27 punti. Ogni opzione indica il costo del punteggio.</p>
        <p class:over-budget={remaining < 0} class="budget" aria-live="polite">
          {#if remaining < 0}
            Budget superato di {Math.abs(remaining)} {remaining === -1 ? 'punto' : 'punti'}
          {:else}
            Punti rimasti <strong>{remaining}</strong> / {budget}
          {/if}
        </p>
      {:else if value.method === 'physical-rolls'}
        <p>Tira quattro d6 per caratteristica, scarta il dado più basso e inserisci la somma degli altri tre. Per esempio, con 6, 5, 3 e 1 inserisci 14.</p>
      {:else}
        <p>Assegna 15, 14, 13, 12, 10 e 8. Puoi usare ogni punteggio una volta.</p>
      {/if}
    </div>

    <div class="ability-grid">
      {#each abilities as key (key)}
        {@const score = value.scores[key]}
        {@const fieldId = formId + '-' + key}
        <div class="campaign-form ability">
          <label for={fieldId}>{abilityLabels[key]}</label>
          {#if value.method === 'point-buy'}
            <select id={fieldId} value={score} aria-describedby={formId + '-rule'} onchange={(event) => chooseScore(key, Number(event.currentTarget.value))}>
              {#each Object.entries(costs) as [points, cost] (points)}
                <option value={Number(points)}>{points} · {cost} {cost === 1 ? 'punto' : 'punti'}</option>
              {/each}
            </select>
          {:else if value.method === 'standard-array'}
            <select id={fieldId} value={score} aria-describedby={formId + '-rule'} onchange={(event) => chooseScore(key, Number(event.currentTarget.value))}>
              <option value={0}>Scegli un valore</option>
              {#each standardArray as points (points)}
                <option value={points} disabled={points !== score && Object.values(value.scores).includes(points)}>{points}</option>
              {/each}
            </select>
          {:else}
            {@const invalid = score !== 0 && (score < 3 || score > 18)}
            <input id={fieldId} type="number" min="3" max="18" step="1" inputmode="numeric"
              value={score || undefined}
              autocomplete="off" data-op-ignore
              aria-invalid={invalid} aria-describedby={invalid ? formId + '-rule ' + fieldId + '-error' : formId + '-rule'}
              oninput={(event) => {
                const nextScore = event.currentTarget.valueAsNumber;
                chooseScore(key, Number.isInteger(nextScore) && nextScore >= -2147483648 && nextScore <= 2147483647 ? nextScore : 0);
              }} />
            {#if invalid}<span id={fieldId + '-error'} class="ability-error">Inserisci un totale da 3 a 18.</span>{/if}
          {/if}
        </div>
      {/each}
    </div>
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

  legend {
    margin-block-end: .65rem;
    padding: 0;
    font: 1.65rem/1.1 var(--heading);
  }

  .method {
    max-width: 19rem;
  }

  .rule {
    display: grid;
    gap: .3rem;
    color: var(--muted);
    font-size: .9rem;
    line-height: 1.4;
  }

  .rule p {
    margin: 0;
  }

  .budget {
    color: var(--gold);
    font-variant-numeric: tabular-nums;
  }

  .budget strong {
    font-size: 1.1em;
  }

  .budget.over-budget,
  .ability-error {
    color: #ffccd1;
  }

  .ability-error {
    font-size: .8rem;
  }

  .ability-grid {
    display: grid;
    grid-template-columns: 1fr;
    gap: .65rem;
  }

  @container abilities (width >= 15.75rem) {
    .ability-grid {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
  }

  @container abilities (width >= 27rem) {
    .ability-grid {
      grid-template-columns: repeat(3, minmax(0, 1fr));
    }
  }

  .ability {
    align-content: start;
    padding: .65rem;
    border: 1px solid var(--border);
    border-radius: .35rem;
    background: var(--raised);
  }

  .ability :where(select, input) {
    margin: 0;
  }
</style>
