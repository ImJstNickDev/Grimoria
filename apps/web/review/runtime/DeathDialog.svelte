<script lang="ts">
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

  const uid = $props.id();
  let total = $state<number | undefined>(undefined);

  // The review characters have no death-save modifier, so the total is the physical d20.
  function preview(total: number | undefined) {
    if (total === undefined || !Number.isInteger(total) || total < 1 || total > 20) {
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

<ReviewDialog title="Tiro salvezza contro morte" {onclose}>
  <form onsubmit={submit}>
    <dl class="tracks">
      <div>
        <dt>Successi</dt>
        <dd class="success">{successes}<span> / 3</span></dd>
      </div>
      <div>
        <dt>Fallimenti</dt>
        <dd class="danger">{failures}<span> / 3</span></dd>
      </div>
    </dl>

    <div class="roll-field">
      <label for={uid + '-total'}>Totale del tiro</label>
      <input id={uid + '-total'} bind:value={total} type="number" inputmode="numeric"
        min="1" max="20" step="1" placeholder="1–20" required />
    </div>

    <div class="preview" class:success={result?.tone === 'success'} class:danger={result?.tone === 'danger'}
      role="status" aria-atomic="true">
      {#if result}{result.description}{/if}
    </div>

    <footer>
      <button class="shell-button shell-plain" type="button" onclick={onclose}>Annulla</button>
      <button class="shell-button shell-primary" type="submit" disabled={!result}>Registra il tiro</button>
    </footer>
  </form>
</ReviewDialog>

<style>
  form > :not(:first-child, .preview:empty) {
    margin-block-start: var(--space-4);
  }

  .tracks {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-3);
    margin: 0;
  }

  .tracks {
    padding-block: var(--space-2);
    border-block: 1px solid var(--border);
  }

  dt {
    color: var(--muted);
    font-size: var(--caption-size);
    font-weight: var(--weight-regular);
  }

  dd {
    margin: var(--space-1) 0 0;
    font: var(--weight-semibold) 1.25rem/1.1 var(--sans);
    font-variant-numeric: var(--numeric);
  }

  dd span {
    color: var(--muted);
    font-size: var(--label-size);
  }

  .roll-field {
    display: grid;
    align-content: start;
    gap: var(--space-1);
  }

  label {
    color: var(--ink);
    font-size: var(--label-size);
    font-weight: var(--weight-semibold);
  }

  input {
    box-sizing: border-box;
    inline-size: 7rem;
    min-block-size: var(--control-min);
    margin-block-start: var(--space-1);
    padding: var(--space-2);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-control);
    background: var(--bg);
    color: var(--ink);
    font: inherit;
    font-size: 1.5rem;
    font-variant-numeric: var(--numeric);
  }

  .success {
    color: var(--success);
  }

  .danger {
    color: var(--danger);
  }

  .preview:not(:empty) {
    padding: var(--space-3);
    border-inline-start: 2px solid currentColor;
    border-radius: var(--radius-control);
    background: var(--bg);
    font-size: var(--label-size);
  }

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
