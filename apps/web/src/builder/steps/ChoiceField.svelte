<script lang="ts">
  import type { Snippet } from 'svelte';
  import { diagnosticLabel } from '../labels';
  import type { BuildInput, ChoiceOption, ChoiceView } from '../api';

  let {choice, input, onChange, disabled = false, pending = false, optionDetail}: {
    choice: ChoiceView;
    input: BuildInput;
    onChange: (value: BuildInput) => void;
    disabled?: boolean;
    pending?: boolean;
    optionDetail?: Snippet<[ChoiceOption]>;
  } = $props();

  const uid = $props.id();
  const selected = $derived(input.choices[choice.id] ?? []);
  const missing = $derived(selected.filter(id => !choice.options.some(option => option.id === id)));

  function update(ids: string[]) {
    if (pending || disabled) return;
    onChange({...input, choices: {...input.choices, [choice.id]: ids}});
  }

  function toggle(option: ChoiceOption, checked: boolean) {
    if (pending || disabled) return;
    if (!checked) return update(selected.filter(id => id !== option.id));
    if (!option.available || selected.includes(option.id)) return;
    if (choice.max === 1) update([option.id]);
    else if (selected.length < choice.max) update([...selected, option.id]);
  }
</script>

<fieldset class="step-choices" {disabled} aria-busy={pending} aria-describedby={uid + '-count'}>
  <legend>{choice.label}</legend>
  <p id={uid + '-count'} class="campaign-muted" aria-live="polite">
    {#if choice.min === choice.max}{selected.length} di {choice.max} {choice.max === 1 ? 'scelta' : 'scelte'}
    {:else}{selected.length} selezionate · da {choice.min} a {choice.max}{/if}
  </p>
  {#each choice.options as option (option.id)}
    {@const checked = selected.includes(option.id)}
    <div class="step-option">
      <label>
        <input type={choice.min === 1 && choice.max === 1 ? 'radio' : 'checkbox'}
          name={uid} {checked} aria-disabled={pending || undefined}
          onclick={(event) => { if (pending) event.preventDefault(); }}
          onkeydown={(event) => {
            if (pending && [' ', 'ArrowDown', 'ArrowUp', 'ArrowLeft', 'ArrowRight'].includes(event.key)) event.preventDefault();
          }}
          disabled={!checked && (!option.available || (choice.max !== 1 && selected.length >= choice.max))}
          onchange={(event) => toggle(option, event.currentTarget.checked)} />
        <span>{option.name}</span>
      </label>
      {#if !option.available && option.issues.length}
        <small class="campaign-muted">{[...new Set(option.issues.map(diagnosticLabel))].join(' · ')}</small>
      {/if}
      {@render optionDetail?.(option)}
    </div>
  {/each}
  {#if missing.length}
    <p class="campaign-problem">Una scelta precedente richiede una nuova selezione.</p>
    <button type="button" aria-disabled={pending || undefined} onclick={() => update(selected.filter(id => !missing.includes(id)))}>Rimuovi scelte non disponibili</button>
  {/if}
</fieldset>

<style>
  .step-choices { border: 0; padding: 0; margin: .55rem 0 1rem; min-width: 0; }
  legend { font-weight: 650; }
  .step-choices > p { margin: .15rem 0 .45rem; }
  .step-option { min-width: 0; padding: .18rem 0; }
  .step-option label { display: flex; align-items: center; gap: .55rem; min-height: 2.7rem; width: fit-content; cursor: pointer; }
  .step-option label:has(input:disabled) { cursor: default; }
  .step-option label span { overflow-wrap: anywhere; }
  .step-option input { width: 1.15rem; height: 1.15rem; flex-shrink: 0; }
  .step-option small { display: block; margin-inline-start: 1.7rem; }
</style>
