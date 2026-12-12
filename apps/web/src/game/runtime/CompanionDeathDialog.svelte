<script lang="ts">
  import { untrack } from 'svelte';
  import { latestRequest } from '../../campaigns/view';
  import { hitPointError } from '../hp-api';
  import { hpInteger, prepareHitPointOperation, previewMatches } from '../hp-model';
  import type { HitPointOperation, HitPointPreview, HitPointView, PreparedOperation } from '../hp-model';
  import NumberKeypad from './NumberKeypad.svelte';
  import CompanionDialog from './CompanionDialog.svelte';

  let { snapshot, busy, checking, problem, onclose, preview, submit, preferCorrection = false }: {
    snapshot: HitPointView;
    preferCorrection?: boolean;
    busy: boolean;
    checking: boolean;
    problem: string;
    onclose: () => void;
    preview: (operation: PreparedOperation, signal: AbortSignal) => Promise<HitPointPreview>;
    submit: (operation: PreparedOperation) => Promise<void>;
  } = $props();

  const initial = untrack(() => snapshot);
  const previews = latestRequest();
  let natural = $state<number>();
  let total = $state<number>();
  let modified = $state(false);
  let wasCorrecting = $state(untrack(() => preferCorrection || !initial.capabilities.recordDeathSave));
  let successes = $state(Math.min(2, initial.life.successes));
  let failures = $state(Math.min(2, initial.life.failures));
  let stable = $state(initial.life.state === 'stable');
  let accepted = $state.raw<{ input: PreparedOperation; reply: HitPointPreview }>();
  let previewProblem = $state('');
  const physicalDice = $derived(snapshot.deathSavePhysicalDice);
  let enteredWithToken = $state(initial.deathSavePhysicalDice?.token);
  const uid = $props.id();

  const correction = $derived(snapshot.capabilities.correctDeathSaves && (wasCorrecting || !snapshot.capabilities.recordDeathSave));
  const command = $derived.by((): HitPointOperation | null => {
    if (correction) return { kind: 'correctDeathSaves', successes: stable ? 0 : successes, failures: stable ? 0 : failures, stable };
    if (!snapshot.capabilities.recordDeathSave || !hpInteger(natural, 1) || natural > 20) return null;
    if (enteredWithToken !== physicalDice?.token) return null;
    const final = modified ? total : physicalDice ? undefined : natural;
    if (final === undefined || !Number.isInteger(final) || final < -2_147_483_648 || final > 2_147_483_647) return null;
    return { kind: 'deathSave', natural, total: final, expectedPhysicalDice: physicalDice?.token };
  });
  const result = $derived(accepted && previewMatches(accepted.input, snapshot, command) ? accepted.reply : null);
  const stabilized = $derived(result?.life.state === 'stable' && snapshot.life.state === 'dying' && !correction);
  const positive = $derived(result && !correction &&
    (stabilized || result.life.state === 'healthy' || result.life.successes > snapshot.life.successes));
  const negative = $derived(result && !correction && result.life.failures > snapshot.life.failures);

  $effect(() => {
    const currentToken = physicalDice?.token;
    if (enteredWithToken !== currentToken) {
      enteredWithToken = currentToken;
      total = undefined;
    }
  });

  $effect(() => {
    const input = !checking && command ? prepareHitPointOperation(snapshot, command) : null;
    previewProblem = '';
    if (!input) return;
    const request = previews.begin();
    const timer = window.setTimeout(async () => {
      try {
        const reply = await preview(input, request.signal);
        if (request.current() && reply.revision === input.revision) accepted = { input, reply };
      } catch (error) {
        if (request.current()) previewProblem = hitPointError(error, 'Impossibile calcolare il tiro.');
      }
    }, 140);
    return () => { window.clearTimeout(timer); previews.cancel(); };
  });

  function apply(event: SubmitEvent) {
    event.preventDefault();
    if (command && result && !busy && !checking) void submit(prepareHitPointOperation(snapshot, command));
  }
</script>

<CompanionDialog title="Tiro salvezza contro morte" {onclose} {busy} --review-title-size="clamp(1.75rem, 3vw, 2rem)">
  <form onsubmit={apply} aria-busy={checking || busy}>
    <dl class="tracks" aria-label="Anteprima dei tiri contro morte" aria-live="polite">
      <div>
        <dt>Successi</dt>
        <dd class="success">{stabilized ? 3 : result?.life.successes ?? snapshot.life.successes}<span> / 3</span></dd>
      </div>
      <div>
        <dt>Fallimenti</dt>
        <dd class="danger">{result?.life.failures ?? snapshot.life.failures}<span> / 3</span></dd>
      </div>
    </dl>

    {#if snapshot.capabilities.recordDeathSave && snapshot.capabilities.correctDeathSaves}
      <div class="choice">
        <label><input type="checkbox" bind:checked={wasCorrecting} disabled={busy} /> Correggi lo stato</label>
      </div>
    {/if}

    <fieldset class="roll-field" disabled={busy} class:positive class:negative>
      {#if correction}
        <label for={uid + '-successes'}>Successi</label>
        <select id={uid + '-successes'} bind:value={successes} disabled={stable}>{#each [0, 1, 2] as count}<option value={count}>{count}</option>{/each}</select>
        <label for={uid + '-failures'}>Fallimenti</label>
        <select id={uid + '-failures'} bind:value={failures} disabled={stable}>{#each [0, 1, 2] as count}<option value={count}>{count}</option>{/each}</select>
        <label class="choice"><input type="checkbox" bind:checked={stable} /> Stabilizzato</label>
      {:else}
        {#if physicalDice}
          <p>Includi nel totale
            {#each physicalDice.dice as die}
              <strong>{die.sign === 'subtract' ? '−' : '+'}{die.count}d{die.sides}</strong>
            {/each}
          </p>
        {/if}
        {#if modified}
          <p class="natural">Risultato naturale: {natural}</p>
          <NumberKeypad label="Totale del tiro" value={total} min={-2_147_483_648} max={2_147_483_647} placeholder="—"
            onchange={value => total = value} />
        {:else}
          <NumberKeypad label="Risultato naturale del d20" value={natural} min={1} max={20} placeholder="—"
            onchange={value => { natural = value; total = undefined; }} />
        {/if}
        <label class="choice"><input type="checkbox" bind:checked={modified} disabled={natural === undefined} /> Totale modificato</label>
      {/if}
    </fieldset>

    {#if previewProblem || problem}<p class="problem" role="alert">{problem || previewProblem}</p>{/if}
    {#if result?.resolution?.healingPrevented}<p role="status">Un effetto impedisce il recupero del punto ferita.</p>{/if}
    {#if result?.life.state === 'stable'}<p role="status">Stabilizzato a 0 PF.</p>{/if}
    {#if result?.life.state === 'pending'}<p role="status">Esito in attesa del Dungeon Master.</p>{/if}
    <footer>
      <button class="shell-button shell-plain" type="button" disabled={busy} onclick={onclose}>Annulla</button>
      <button class="shell-button shell-primary" type="submit" disabled={!result || busy || checking}>{correction ? 'Salva correzione' : 'Registra il tiro'}</button>
    </footer>
  </form>
</CompanionDialog>

<style>
  form { position: relative; font-size: 1.125rem; }
  form > :not(:first-child) { margin-block-start: var(--space-4); }
  .tracks {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-3);
    margin: 0;
    text-align: center;
    padding-block: var(--space-2);
    border-block: 1px solid var(--border);
  }
  dt { color: var(--muted); font-size: 1.125rem; font-weight: var(--weight-regular); }
  dd {
    margin: var(--space-1) 0 0;
    font: var(--weight-semibold) 2rem/1.1 var(--sans);
    font-variant-numeric: var(--numeric);
  }
  dd span { color: var(--muted); font-size: 1.125rem; }
  .success { color: var(--success); }
  .danger, .problem { color: var(--danger); }
  .roll-field { display: grid; width: min(100%, 16rem); gap: var(--space-2); padding: 0; border: 0; margin-inline: auto; --keypad-value-size: 2.5rem; }
  .positive { --keypad-ink: var(--success); }
  .negative { --keypad-ink: var(--danger); }
  .choice, .natural { margin: 0; color: var(--muted); font-size: var(--caption-size); }
  label.choice { display: flex; align-items: center; gap: var(--space-2); min-block-size: var(--control-min); }
  footer button { font-size: 1.125rem; }
  footer {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: var(--space-2);
    padding-block-start: var(--space-3);
    border-block-start: 1px solid var(--border);
  }
  @media (max-width: 24rem) { footer > button { flex: 1 1 auto; } }
</style>
