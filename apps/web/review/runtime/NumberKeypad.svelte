<script lang="ts">
  let { label, value, min = 0, max, placeholder = '0', onchange }: {
    label: string;
    value: number | undefined;
    min?: number;
    max: number;
    placeholder?: string;
    onchange: (value: number | undefined) => void;
  } = $props();

  function allowed(text: string) {
    const number = Number(text);
    return /^\d+$/.test(text) && Number.isSafeInteger(number) && number >= min && number <= max;
  }

  function enterDigits(text: string) {
    if (text && !allowed(text)) return false;
    onchange(text ? Number(text) : undefined);
    return true;
  }
</script>

  <fieldset class="quantity">
    <legend>{label}</legend>
    <div class="keypad">
      <div class="readout">
        <input aria-label={label} type="text" inputmode="none" autocomplete="off" {placeholder}
          value={value ?? ''} oninput={({ currentTarget }) => {
            if (!enterDigits(currentTarget.value)) currentTarget.value = String(value ?? '');
          }} />
        <button type="button" class="erase" aria-label="Cancella ultima cifra" disabled={value === undefined}
          onclick={() => enterDigits(String(value ?? '').slice(0, -1))}>
          <svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round" aria-hidden="true">
            <path d="M9 5h12v14H9l-7-7zM11 9l6 6m0-6-6 6"/>
          </svg>
        </button>
      </div>
      <div class="digits">
        {#each [1,2,3,4,5,6,7,8,9,0] as digit}
          <button type="button" onclick={() => enterDigits(String(value ?? '') + digit)}
            disabled={!allowed(String(value ?? '') + digit)}>{digit}</button>
        {/each}
      </div>
    </div>
  </fieldset>

<style>
  fieldset { container-type: inline-size; margin: 0; padding: 0; border: 0; min-inline-size: 0; }
  legend { padding: 0; margin-block-end: var(--space-2); font-weight: var(--weight-semibold); }
  .keypad { display: flex; align-items: center; flex-wrap: wrap; gap: var(--space-2) var(--space-4); }
  .readout { display: flex; align-items: center; border-block-end: 1px solid var(--accent); }
  .readout input {
    width: 5.5ch; padding: var(--space-1) 0; border: 0; background: transparent; color: var(--ink);
    font: var(--weight-semibold) 2rem/1.2 var(--sans); font-variant-numeric: tabular-nums;
  }
  .digits { display: grid; grid-template-columns: repeat(5, minmax(var(--control-min), 1fr)); gap: var(--space-1); }
  .keypad button {
    display: grid; place-items: center; min-width: var(--control-min); min-height: var(--control-min); padding: 0;
    border: 0; border-radius: var(--radius-control); color: var(--ink); background: transparent;
    font: var(--weight-medium) 1.375rem/1 var(--sans); touch-action: manipulation; cursor: pointer;
  }
  .digits button { background: color-mix(in srgb, var(--accent) 8%, transparent); }
  .keypad button:enabled:hover, .keypad button:active { color: var(--accent); background: var(--raised); }
  .keypad button:disabled { opacity: .4; }
  @container (max-width: 15rem) {
    .digits { grid-template-columns: repeat(4, minmax(44px, 1fr)); }
  }
  @media (max-width: 30rem) {
    .keypad { display: grid; }
    .readout { justify-self: start; }
  }
</style>
