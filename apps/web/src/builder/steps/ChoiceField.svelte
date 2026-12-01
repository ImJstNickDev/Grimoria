<script lang="ts">
  import type { Snippet } from 'svelte';
  import { diagnosticLabel } from '../labels';
  import type { BuildInput, ChoiceOption, ChoiceView } from '../api';

  let {choice, input, onChange, disabled = false, pending = false, optionDetail, cards = false, confirmed}: {
    choice: ChoiceView;
    input: BuildInput;
    onChange: (value: BuildInput) => void;
    disabled?: boolean;
    pending?: boolean;
    cards?: boolean;
    confirmed?: readonly string[];
    optionDetail?: Snippet<[ChoiceOption]>;
  } = $props();

  const uid = $props.id();
  const selected = $derived(input.choices[choice.id] ?? []);
  const missing = $derived(selected.filter(id => !choice.options.some(option => option.id === id)));

  const acceptedCount = $derived(confirmed?.length ?? selected.length);
  const needsReview = $derived(confirmed !== undefined && selected.some(id => !confirmed?.includes(id)));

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

{#snippet options()}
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
{/snippet}

<fieldset class="step-choices" class:cards {disabled} aria-busy={pending} aria-describedby={uid + '-count'}>
  <legend>{choice.label}</legend>
  <p id={uid + '-count'} class="campaign-muted" aria-live="polite">
    {#if choice.min === choice.max}{acceptedCount} di {choice.max} {choice.max === 1 ? 'scelta' : 'scelte'}{confirmed === undefined ? '' : choice.max === 1 ? ' confermata' : ' confermate'}
    {:else}{acceptedCount} {confirmed === undefined ? 'selezionate' : 'confermate'} · da {choice.min} a {choice.max}{/if}
  </p>
  {#if needsReview && !pending}<p class="campaign-problem">Rivedi le opzioni che richiedono una nuova selezione.</p>{/if}
  {#if cards}
    <div class="card-options">{@render options()}</div>
  {:else}
    {@render options()}
  {/if}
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
  .card-options { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 8rem), 1fr)); gap: .45rem; }
  .cards .step-option { border: 1px solid var(--border); border-radius: .45rem; padding: 0 .45rem .25rem; }
  .cards .step-option:has(input:checked) { border-color: var(--gold); background: color-mix(in srgb, var(--gold) 8%, transparent); }
  .cards .step-option:focus-within { outline: 1px solid var(--gold); outline-offset: 2px; }
  .cards .step-option label { width: 100%; }
  .step-option small { display: block; margin-inline-start: 1.7rem; }
</style>
