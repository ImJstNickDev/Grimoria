<script lang="ts">
  import { catalogName } from '../api';
  import { hitPointRows, verifiedHitPoints } from '../stats-steps';
  import type { StepProps } from '../step-types';

  let {input, evaluation, options, disabled, pending = false, onChange}: StepProps = $props();
  const formId = $props.id();
  const rows = $derived(hitPointRows(input, evaluation));
  const maximum = $derived(pending ? null : verifiedHitPoints(rows, evaluation));
  const signed = (amount: number) => amount < 0 ? `−${Math.abs(amount)}` : `+${amount}`;

  function changeRoll(level: number, roll?: number) {
    const hpRolls = {...input.hpRolls};
    if (roll == null) delete hpRolls[level];
    else hpRolls[level] = roll;
    onChange({...input, hpRolls});
  }
</script>

{#if !rows.length}
  <p class="campaign-muted">Scegli una classe per calcolare i punti ferita.</p>
{:else}
  <div class="hit-point-total" role="status" aria-atomic="true" aria-busy={pending}>
    <span>PF massimi</span>
    <strong>{maximum?.value ?? '—'}</strong>
    <span class="constitution">
      Modificatore di Costituzione {rows[0].constitution == null ? '—' : signed(rows[0].constitution)}
    </span>
  </div>
  {#if !pending && rows[0].constitution == null}
    <p class="campaign-muted">Completa i punteggi di caratteristica per calcolare i punti ferita.</p>
  {/if}

  <ol class="hit-point-levels">
    {#each rows as row (row.level)}
      {@const levelId = `${formId}-${row.level}`}
      <li class="hit-point-level">
        <div class="level-heading">
          <h3>Livello {row.level}</h3>
          <p>{catalogName(row.class, options)}{#if row.classLevel} · livello di classe {row.classLevel}{/if}</p>
        </div>
        <p class="hit-die">Dado vita <strong>{row.sides == null ? '—' : `d${row.sides}`}</strong></p>
        {#if row.method === 'maximum'}
          <div class="hit-method">
            <span>Massimo del dado vita</span>
            {#if row.roll != null}
              <button type="button" class="shell-button" {disabled} onclick={() => changeRoll(row.level)}>Rimuovi tiro dal primo livello</button>
            {/if}
          </div>
        {:else}
          <div class="hit-method campaign-form">
            <label for={levelId + '-method'}>Metodo al livello {row.level}</label>
            <select id={levelId + '-method'} value={row.method} disabled={disabled || (row.sides == null && row.roll == null)}
              onchange={(event) => changeRoll(row.level, event.currentTarget.value === 'physical' ? 0 : undefined)}>
              <option value="fixed">Valore fisso{row.sides == null ? '' : ` · ${Math.floor(row.sides / 2) + 1}`}</option>
              <option value="physical" disabled={row.sides == null && row.roll == null}>Tiro fisico</option>
            </select>
            {#if row.method === 'physical'}
              <label for={levelId + '-roll'}>Risultato del dado vita al livello {row.level}</label>
              <input id={levelId + '-roll'} type="number" min="1" max={row.sides ?? undefined} step="1" inputmode="numeric"
                autocomplete="off" data-op-ignore value={row.roll || undefined} disabled={disabled || row.sides == null}
                aria-invalid={row.base == null} aria-describedby={row.sides != null && row.base == null ? levelId + '-error' : undefined}
                oninput={(event) => {
                  const roll = event.currentTarget.valueAsNumber;
                  changeRoll(row.level, Number.isInteger(roll) && roll >= 1 && roll <= 255 ? roll : 0);
                }} />
              {#if row.sides != null && row.base == null}
                <span id={levelId + '-error'} class="roll-error">Inserisci un risultato da 1 a {row.sides}.</span>
              {/if}
            {/if}
          </div>
        {/if}
        <dl class="level-values">
          <div><dt>Dado</dt><dd>{row.base ?? '—'}</dd></div>
          <div><dt>Costituzione</dt><dd>{row.constitution == null ? '—' : signed(row.constitution)}</dd></div>
          {#if row.minimum > 0}<div><dt>Minimo di livello</dt><dd>{signed(row.minimum)}</dd></div>{/if}
          <div><dt>PF del livello</dt><dd class="level-total">{row.total ?? '—'}</dd></div>
        </dl>
        {#if !pending && row.sides == null}
          <p class="campaign-muted no-die">Dado vita non disponibile per questo livello.</p>
        {/if}
      </li>
    {/each}
  </ol>

  {#if maximum && (maximum.adjustments.length || maximum.overrideValue != null)}
    <section class="adjustments" aria-label="Altri contributi ai punti ferita">
      <h3>Altri contributi ai PF</h3>
      <ul>
        {#each maximum.adjustments as contribution}
          {#if contribution.source}
            <li>{catalogName(contribution.source, options)} · {contribution.operation === 'add' ? signed(contribution.amount) : contribution.amount}</li>
          {/if}
        {/each}
        {#if maximum?.overrideValue != null}<li>Valore impostato dal Dungeon Master · {maximum.overrideValue}</li>{/if}
      </ul>
    </section>
  {/if}
{/if}

<style>
  .hit-point-total {
    display: flex;
    flex-wrap: wrap;
    gap: .45rem .8rem;
    align-items: baseline;
    padding: .8rem 1rem;
    border: 1px solid var(--border);
    border-radius: .45rem;
    background: var(--raised);
  }

  .hit-point-total strong { color: var(--gold); font: 2rem/1 var(--heading); }
  .constitution { color: var(--muted); font-size: .9rem; }
  .hit-point-levels { display: grid; gap: .65rem; margin: 0; padding: 0; list-style: none; }
  .hit-point-level {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: baseline;
    gap: .65rem 1rem;
    padding: .8rem 1rem;
    border: 1px solid var(--border);
    border-radius: .45rem;
  }

  h3 { margin: 0; font: 1.45rem/1 var(--heading); }
  .level-heading p, .hit-die, .no-die { margin: 0; }
  .level-heading p { color: var(--muted); font-size: .9rem; margin-block-start: .25rem; }
  .hit-die { color: var(--muted); white-space: nowrap; }
  .hit-die strong { color: var(--gold); }
  .hit-method { grid-column: 1 / -1; max-width: 20rem; }
  .roll-error { color: #ffccd1; font-size: .85rem; }
  .level-values { grid-column: 1 / -1; display: flex; flex-wrap: wrap; gap: .45rem 1rem; margin: 0; }
  .level-values dt { color: var(--muted); font-size: .8rem; }
  .level-values dd { margin: 0; font-size: 1.1rem; font-variant-numeric: tabular-nums; }
  .level-values .level-total { color: var(--gold); font-weight: 600; }
  .no-die { grid-column: 1 / -1; }
  .adjustments ul { margin-block-end: 0; padding-inline-start: 1.2rem; }
</style>
