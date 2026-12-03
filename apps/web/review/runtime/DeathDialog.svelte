<script lang="ts">
  import NumberKeypad from './NumberKeypad.svelte';
  import ReviewDialog from './ReviewDialog.svelte';

  type Outcome = {
    total: number;
    successes: number;
    failures: number;
    status: 'down' | 'stable' | 'pending' | 'awake';
  };

  let { onclose, onresult, successes, failures }: {
    onclose: () => void;
    onresult: (outcome: Outcome) => void;
    successes: number;
    failures: number;
  } = $props();

  let total = $state<number | undefined>(undefined);

  function preview(total: number | undefined) {
    if (total === undefined || !Number.isSafeInteger(total) || total < 1) {
      return null;
    }
    if (total === 20) {
      return {
        outcome: { total, successes: 0, failures: 0, status: 'awake' },
        description: '20 naturale. Recuperi 1 PF.',
        tone: 'success',
      } as const;
    }

    const success = total !== 1 && total >= 10;
    const nextSuccesses = Math.min(3, successes + Number(success));
    const nextFailures = Math.min(3, failures + (total === 1 ? 2 : Number(!success)));
    const status = nextSuccesses === 3 ? 'stable' : nextFailures === 3 ? 'pending' : 'down';
    const result = total === 1 ? '1 naturale. Due fallimenti.' : success ? 'Un successo.' : 'Un fallimento.';
    const state = status === 'stable' ? ' Ti stabilizzi a 0 PF.'
      : status === 'pending' ? ' Esito in attesa del Dungeon Master.' : '';

    return {
      outcome: { total, successes: nextSuccesses, failures: nextFailures, status },
      description: result + state,
      tone: success ? 'success' : 'danger',
    } as const;
  }

  const result = $derived(preview(total));

  function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!result) return;
    onresult(result.outcome);
    onclose();
  }
</script>

<ReviewDialog title="Tiro salvezza contro morte" {onclose} --review-title-size="clamp(1.75rem, 3vw, 2rem)">
  <form onsubmit={submit}>
    <dl class="tracks" aria-label="Anteprima dei tiri contro morte">
      <div>
        <dt>Successi</dt>
        <dd class="success">{result?.outcome.successes ?? successes}<span> / 3</span></dd>
      </div>
      <div>
        <dt>Fallimenti</dt>
        <dd class="danger">{result?.outcome.failures ?? failures}<span> / 3</span></dd>
      </div>
    </dl>

    <div class="roll-field" class:positive={result?.tone === 'success'} class:negative={result?.tone === 'danger'}>
      <NumberKeypad label="Totale del tiro" value={total} min={1} max={Number.MAX_SAFE_INTEGER} placeholder="—" onchange={value => total = value} />
    </div>

    <div class="sr-only" role="status" aria-atomic="true">
      {#if result}{result.description} Successi {result.outcome.successes} su 3. Fallimenti {result.outcome.failures} su 3.{/if}
    </div>
    {#if result?.outcome.status === 'awake'}<p class="special">Recuperi 1 PF.</p>{/if}
    <footer>
      <button class="shell-button shell-plain" type="button" onclick={onclose}>Annulla</button>
      <button class="shell-button shell-primary" type="submit" disabled={!result}>Registra il tiro</button>
    </footer>
  </form>
</ReviewDialog>

<style>
  form { position: relative; font-size: 1.125rem; }
  form > :not(:first-child, .sr-only) {
    margin-block-start: var(--space-4);
  }

  .tracks {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-3);
    margin: 0;
    text-align: center;
    padding-block: var(--space-2);
    border-block: 1px solid var(--border);
  }

  dt {
    color: var(--muted);
    font-size: 1.125rem;
    font-weight: var(--weight-regular);
  }

  dd {
    margin: var(--space-1) 0 0;
    font: var(--weight-semibold) 2rem/1.1 var(--sans);
    font-variant-numeric: var(--numeric);
  }

  dd span {
    color: var(--muted);
    font-size: 1.125rem;
  }

  .success {
    color: var(--success);
  }

  .danger {
    color: var(--danger);
  }

  .roll-field { width: min(100%, 16rem); margin-inline: auto; --keypad-value-size: 2.5rem; }
  .positive { --keypad-ink: var(--success); }
  .negative { --keypad-ink: var(--danger); }
  .sr-only { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
  .special { text-align: center; color: var(--success); }
  footer button { font-size: 1.125rem; }
  footer {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: var(--space-2);
    padding-block-start: var(--space-3);
    border-block-start: 1px solid var(--border);
  }

  @media (max-width: 24rem) {
    footer > button {
      flex: 1 1 auto;
    }
  }
</style>
