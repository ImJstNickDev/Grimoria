<script lang="ts">
  let { label, showLabel = true, value, min = 0, max, placeholder = '0', onchange }: {
    label: string;
    showLabel?: boolean;
    value: number | undefined;
    min?: number;
    max: number;
    placeholder?: string;
    onchange: (value: number | undefined) => void;
  } = $props();

  let signPending = $state(false);
  const digitsEntered = $derived(value === undefined ? (signPending ? '-' : '') : String(value));

  function allowed(text: string) {
    const number = Number(text);
    return /^-?\d+$/.test(text) && Number.isSafeInteger(number) && number >= min && number <= max;
  }

  function enterDigits(text: string) {
    if (text === '-' && min < 0) {
      signPending = true;
      onchange(undefined);
      return true;
    }
    if (text && !allowed(text)) return false;
    signPending = false;
    onchange(text ? Number(text) : undefined);
    return true;
  }
</script>

  <fieldset aria-label={label}>
    {#if showLabel}<legend>{label}</legend>{/if}
    <div class="keypad">
      <div class="readout">
        <input aria-label={label} type="text" inputmode="none" autocomplete="off" {placeholder}
          value={digitsEntered} oninput={({ currentTarget }) => {
            if (!enterDigits(currentTarget.value)) currentTarget.value = digitsEntered;
          }} />

      </div>
      <div class="digits">
        {#each [1,2,3,4,5,6,7,8,9,0] as digit}
          {#if digit === 0 && min < 0}
            <button type="button" aria-label="Cambia segno" disabled={value !== undefined && !allowed(String(-value))}
              onclick={() => enterDigits(value === undefined ? (signPending ? '' : '-') : String(-value))}>±</button>
          {/if}
          <button type="button" class:zero={digit === 0} onclick={() => enterDigits(digitsEntered + digit)}
            disabled={!allowed(digitsEntered + digit)}>{digit}</button>
        {/each}
        <button type="button" class="erase" aria-label="Cancella ultima cifra" disabled={!digitsEntered}
          onclick={() => enterDigits(digitsEntered.slice(0, -1))}>
          <svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round" aria-hidden="true">
            <path d="M9 5h12v14H9l-7-7zM11 9l6 6m0-6-6 6"/>
          </svg>
        </button>
      </div>
    </div>
  </fieldset>

<style>
  fieldset { margin: 0; padding: 0; border: 0; min-inline-size: 0; }
  legend { padding: 0; margin-block-end: var(--space-2); font-weight: var(--weight-semibold); }
  .keypad { display: grid; width: min(100%, 16rem); gap: var(--space-2); }
  .readout { display: flex; align-items: center; border-block-end: 1px solid var(--accent); }
  .readout input {
    width: 100%; text-align: center; padding: var(--space-1) 0; border: 0; background: transparent; color: var(--keypad-ink, var(--ink));
    font: var(--weight-semibold) var(--keypad-value-size, 2rem)/1.2 var(--sans); font-variant-numeric: tabular-nums;
  }
  .digits { display: grid; grid-template-columns: repeat(3, minmax(var(--control-min), 1fr)); gap: var(--space-2); }
  .keypad button {
    display: grid; place-items: center; min-width: var(--control-min); min-height: var(--keypad-key-height, 4rem); padding: 0;
    border: 0; border-radius: var(--radius-control); color: var(--ink); background: transparent;
    font: var(--weight-medium) 1.625rem/1 var(--sans); touch-action: manipulation; cursor: pointer;
  }
  .digits button { background: color-mix(in srgb, var(--accent) 8%, transparent); }
  .keypad button:enabled:hover, .keypad button:active { color: var(--accent); background: var(--raised); }
  .keypad button:disabled { opacity: .4; }
  .zero { grid-column: 2; }
</style>
