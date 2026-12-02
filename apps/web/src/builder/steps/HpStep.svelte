<script lang="ts">
  import { tick } from 'svelte';
  import { catalogName, referenceKey } from '../api';
  import type { DerivedContribution } from '../api';
  import { hitPointRows, verifiedHitPoints } from '../stats-steps';
  import type { StepProps } from '../step-types';

  let {input, evaluation, options, disabled, pending = false, onChange}: StepProps = $props();
  const formId = $props.id();
  const rows = $derived(hitPointRows(input, evaluation));
  const maximum = $derived(pending ? null : verifiedHitPoints(rows, evaluation));
  const minimum = $derived(rows.reduce((sum, row) => sum + row.minimum, 0));
  const dice = $derived.by(() => {
    const classes = new Map<string, {name: string; count: number; sides: number | null}>();
    for (const row of rows) {
      const key = referenceKey(row.class);
      const die = classes.get(key);
      if (die) die.count++;
      else classes.set(key, {name: catalogName(row.class, options), count: 1, sides: row.sides});
    }
    return [...classes.values()];
  });
  const signed = (amount: number) => amount < 0 ? `−${Math.abs(amount)}` : `+${amount}`;

  function adjustmentValue({operation, amount}: DerivedContribution) {
    switch (operation) {
      case 'add': return signed(amount);
      case 'set': return `imposta a ${amount}`;
      case 'multiply': return `×${amount}`;
      case 'minimum': return `minimo ${amount}`;
      case 'maximum': return `massimo ${amount}`;
      default: return String(amount);
    }
  }

  function changeRoll(level: number, roll?: number) {
    const hpRolls = {...input.hpRolls};
    if (roll == null) delete hpRolls[level];
    else hpRolls[level] = roll;
    onChange({...input, hpRolls});
  }

  async function switchMethod(level: number, physical: boolean) {
    changeRoll(level, physical ? 0 : undefined);
    await tick();
    document.getElementById(`${formId}-${level}-${physical ? 'roll' : 'physical'}`)?.focus();
  }
</script>

{#if !rows.length}
  <p class="campaign-muted">Scegli una classe per calcolare i punti ferita.</p>
{:else}
  <div class="hit-point-summary">
    <div class="hit-point-total" role="status" aria-atomic="true" aria-busy={pending}>
      <span>PF massimi</span>
      <strong>{maximum?.value ?? '—'}</strong>
      {#if pending}<span class="campaign-muted">Ricalcolo in corso…</span>
      {:else if !maximum}<span class="campaign-muted">Calcolo da completare</span>{/if}
    </div>
    <ul class="contributions" aria-label="Contributi ai punti ferita">
      {#each dice as die}
        <li>{die.name} · {die.sides == null ? '—' : `${die.count}d${die.sides}`}</li>
      {/each}
      <li>Modificatore di Costituzione {rows[0].constitution == null ? '—' : signed(rows[0].constitution)}</li>
      {#if maximum && minimum > 0}<li>Minimo di livello · {signed(minimum)}</li>{/if}
      {#each maximum?.adjustments ?? [] as contribution}
        {#if contribution.source}<li>{catalogName(contribution.source, options)} · {adjustmentValue(contribution)}</li>{/if}
      {/each}
      {#if maximum?.overrideValue != null}
        <li>PF calcolati · {maximum.calculated}</li>
        <li>Valore impostato dal Dungeon Master · {maximum.overrideValue}</li>
      {/if}
    </ul>
  </div>
  {#if !pending && rows[0].constitution == null}
    <p class="campaign-muted">Completa i punteggi di caratteristica per calcolare i punti ferita.</p>
  {/if}

  <ol class="hit-point-levels" aria-label="Punti ferita per livello">
    {#each rows as row (row.level)}
      {@const levelId = `${formId}-${row.level}`}
      {@const fixed = row.sides == null ? null : Math.floor(row.sides / 2) + 1}
      {@const total = pending ? '—' : row.total ?? '—'}
      <li class="hit-point-level">
        <div class="level-heading">
          <h3>Livello {row.level}</h3>
          <p>{catalogName(row.class, options)}{#if row.classLevel}{' · '}livello di classe {row.classLevel}{/if}</p>
        </div>
        <div class="hit-method">
          {#if row.method === 'maximum'}
            <span>Massimo del dado vita{row.sides == null ? '' : ` · ${row.sides}`}</span>
            {#if row.roll != null}
              <button type="button" class="shell-button" {disabled} onclick={() => changeRoll(row.level)}>Rimuovi tiro dal primo livello</button>
            {/if}
          {:else if row.method === 'fixed'}
            <span>Valore fisso{fixed == null ? '' : ` · ${fixed}`}</span>
            <button type="button" id={levelId + '-physical'} class="shell-button" disabled={disabled || row.sides == null}
              aria-label={`Tiro fisico al livello ${row.level}`} onclick={() => switchMethod(row.level, true)}>Tiro fisico</button>
          {:else}
            <div class="roll-control">
              <label for={levelId + '-roll'}>
                <span class="visually-hidden">Risultato del dado vita al livello {row.level}</span>
                Tiro fisico{row.sides == null ? '' : ` · 1–${row.sides}`}
              </label>
              <input id={levelId + '-roll'} type="number" min="1" max={row.sides ?? undefined} step="1" inputmode="numeric"
                autocomplete="off" data-op-ignore value={row.roll || undefined} disabled={disabled}
                aria-invalid={row.base == null}
                aria-describedby={row.sides != null && row.base == null ? levelId + '-error' : undefined}
                oninput={(event) => {
                  const roll = event.currentTarget.valueAsNumber;
                  changeRoll(row.level, Number.isInteger(roll) && roll >= 1 && roll <= 255 ? roll : 0);
                }} />
              <button type="button" class="shell-button" {disabled}
                aria-label={`Valore fisso al livello ${row.level}${fixed == null ? '' : `, ${fixed}`}`}
                onclick={() => switchMethod(row.level, false)}>Valore fisso</button>
              {#if row.sides != null && row.base == null}
                <p id={levelId + '-error'} class="roll-error">Inserisci un risultato da 1 a {row.sides}.</p>
              {/if}
            </div>
          {/if}
        </div>
        <details class="level-values">
          <summary aria-label={`Dettaglio al livello ${row.level} · ${total} PF`}>{total} PF</summary>
          <dl>
            <div><dt>Dado</dt><dd>{row.base ?? '—'}</dd></div>
            <div><dt>Costituzione</dt><dd>{row.constitution == null ? '—' : signed(row.constitution)}</dd></div>
            {#if row.minimum > 0}<div><dt>Minimo di livello</dt><dd>{signed(row.minimum)}</dd></div>{/if}
          </dl>
        </details>
        {#if !pending && row.sides == null}
          <p class="campaign-muted no-die">Dado vita non disponibile per questo livello.</p>
        {/if}
      </li>
    {/each}
  </ol>
{/if}

<style>
  .hit-point-summary, .hit-point-levels, .level-values dl { display: grid; }
  .hit-point-summary {
    gap: .45rem;
    padding: .65rem .8rem;
    border: 1px solid var(--border);
    border-radius: .45rem;
    background: var(--raised);
  }
  .hit-point-total { display: flex; flex-wrap: wrap; align-items: baseline; gap: .45rem .7rem; }
  .hit-point-total strong { color: var(--gold); font: 2rem/1 var(--heading); }
  .contributions, .hit-point-levels { margin: 0; padding: 0; list-style: none; }
  .contributions { display: flex; flex-wrap: wrap; gap: .25rem .7rem; color: var(--muted); font-size: .9rem; }
  .hit-point-level {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 2fr) minmax(4rem, auto);
    align-items: baseline;
    gap: .4rem .8rem;
    padding: .55rem 0;
    border-block-end: 1px solid var(--border);
  }
  .level-heading h3, p { margin: 0; }
  .level-heading p { color: var(--muted); font-size: .85rem; overflow-wrap: anywhere; }
  .hit-method, .roll-control { display: flex; align-items: center; flex-wrap: wrap; gap: .35rem; }
  .roll-control input {
    width: 4.5rem;
    min-height: 2.75rem;
    padding: .3rem .45rem;
    color: var(--ink);
    background: var(--bg);
    border: 1px solid var(--border);
    border-radius: .4rem;
  }
  .roll-error { flex-basis: 100%; color: var(--error); font-size: .85rem; }
  .level-values summary { color: var(--gold); cursor: pointer; white-space: nowrap; }
  .level-values dl { gap: .15rem; margin: .25rem 0 0; }
  .level-values dl div { display: flex; gap: .45rem; }
  .level-values dt { color: var(--muted); }
  .level-values dt, .level-values dd { margin: 0; font-size: .85rem; }
  .visually-hidden { position: absolute; width: 1px; height: 1px; padding: 0; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
  .no-die { grid-column: 1 / -1; }
  @media (max-width: 700px) {
    .hit-point-level { grid-template-columns: minmax(0, 1fr) auto; }
    .hit-method { grid-column: 1 / -1; grid-row: 2; }
  }
</style>
