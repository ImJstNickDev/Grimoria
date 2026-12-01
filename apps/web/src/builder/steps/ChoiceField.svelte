<script module lang="ts">
  export function choiceFieldCard(opener: HTMLButtonElement) {
    return opener.closest<HTMLElement>('.step-option');
  }
</script>

<script lang="ts">
  import { tick, type Snippet } from 'svelte';
  import { diagnosticLabel } from '../labels';
  import type { BuildInput, ChoiceOption, ChoiceView } from '../api';

  let {choice, input, onChange, disabled = false, pending = false, optionDetail, optionNote, optionHasPreview,
    cards = false, tiles, hideUnavailable = false, confirmed}: {
    choice: ChoiceView;
    input: BuildInput;
    onChange: (value: BuildInput) => void;
    disabled?: boolean;
    pending?: boolean;
    cards?: boolean;
    tiles?: 'selection' | 'compact';
    hideUnavailable?: boolean;
    confirmed?: readonly string[];
    optionDetail?: Snippet<[ChoiceOption, string]>;
    optionNote?: Snippet<[ChoiceOption]>;
    optionHasPreview?: (option: ChoiceOption) => boolean;
  } = $props();

  const uid = $props.id();
  let field = $state<HTMLFieldSetElement>();
  let count = $state<HTMLParagraphElement>();
  const selected = $derived(input.choices[choice.id] ?? []);
  const full = $derived(choice.max !== 1 && selected.length >= choice.max);
  const compact = $derived(tiles === 'compact');
  const visible = $derived(compact || hideUnavailable ? choice.options.filter(option =>
    selected.includes(option.id) || (option.available && (!compact || !full))) : choice.options);
  const missing = $derived(selected.filter(id => !choice.options.some(option => option.id === id)));

  const acceptedCount = $derived(confirmed?.length ?? selected.length);
  const needsReview = $derived(confirmed !== undefined && selected.some(id => !confirmed?.includes(id)));

  function update(ids: string[]) {
    if (pending || disabled) return;
    const focused = document.activeElement;
    onChange({...input, choices: {...input.choices, [choice.id]: ids}});
    if (compact && focused && field?.contains(focused)) {
      void tick().then(() => {
        if (focused.isConnected || document.activeElement !== document.body) return;
        (field?.querySelector<HTMLInputElement>('input:enabled') ?? count)?.focus({preventScroll: true});
      });
    }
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
  {#each visible as option, index (option.id)}
    {@const checked = selected.includes(option.id)}
    {@const invalid = compact && checked && !pending && confirmed !== undefined && !confirmed.includes(option.id)}
    {@const labelId = `${uid}-option-${index}`}
    {@const previewId = labelId + '-preview'}
    <div class="step-option" class:invalid>
      <label>
        <input type={!compact && choice.min === 1 && choice.max === 1 ? 'radio' : 'checkbox'}
          name={uid} {checked} aria-disabled={pending || undefined} aria-invalid={invalid || undefined}
          aria-labelledby={tiles ? labelId : undefined}
          aria-describedby={optionHasPreview?.(option) ? previewId : undefined}
          onclick={(event) => { if (pending) event.preventDefault(); }}
          onkeydown={(event) => {
            if (pending && [' ', 'ArrowDown', 'ArrowUp', 'ArrowLeft', 'ArrowRight'].includes(event.key)) event.preventDefault();
          }}
          disabled={!checked && (!option.available || full)}
          onchange={(event) => toggle(option, event.currentTarget.checked)} />
        {#if tiles}<span class="selection-indicator" aria-hidden="true">{checked ? '✓' : ''}</span>{/if}
        <span id={tiles ? labelId : undefined}>{option.name}</span>
        {@render optionNote?.(option)}
      </label>
      {#if !compact && !option.available && option.issues.length}
        <small class="option-problem campaign-muted">{[...new Set(option.issues.map(diagnosticLabel))].join(' · ')}</small>
      {/if}
      {#if tiles && optionDetail}
        <div class="option-actions">{@render optionDetail(option, previewId)}</div>
      {:else}
        {@render optionDetail?.(option, previewId)}
      {/if}
    </div>
  {/each}
{/snippet}

<fieldset class="step-choices" class:cards={cards || Boolean(tiles)} class:tiles={Boolean(tiles)} class:compact {disabled}
  aria-busy={pending} aria-describedby={uid + '-count'} bind:this={field}>
  <legend>{choice.label}</legend>
  <p id={uid + '-count'} class="campaign-muted" aria-live="polite" tabindex="-1" bind:this={count}>
    {#if choice.min === choice.max}{acceptedCount} di {choice.max} {choice.max === 1 ? 'scelta' : 'scelte'}{confirmed === undefined ? '' : choice.max === 1 ? ' confermata' : ' confermate'}
    {:else}{acceptedCount} {confirmed === undefined ? 'selezionate' : 'confermate'} · da {choice.min} a {choice.max}{/if}
  </p>
  {#if !compact && needsReview && !pending}<p class="campaign-problem">Rivedi le opzioni che richiedono una nuova selezione.</p>{/if}
  {#if cards || tiles}
    <div class="card-options">{@render options()}</div>
  {:else}
    {@render options()}
  {/if}
  {#if missing.length}
    {#if !compact}<p class="campaign-problem">Una scelta precedente richiede una nuova selezione.</p>{/if}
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
  .option-problem { display: block; margin-inline-start: 1.7rem; }
  .tiles .card-options {
    grid-template-columns: repeat(auto-fill, minmax(min(100%, 9rem), 1fr));
    gap: 8px;
  }
  .tiles.compact .card-options { grid-template-columns: repeat(auto-fill, minmax(min(100%, 7.5rem), 1fr)); }
  .tiles .step-option {
    display: grid;
    align-content: space-between;
    position: relative;
    gap: 4px;
    padding: 0;
    border-radius: 8px;
    background: var(--surface);
  }
  .tiles .step-option:has(input:checked) { background: color-mix(in srgb, var(--gold) 9%, var(--surface)); }
  .tiles .step-option.invalid { border-color: var(--danger, #eb9191); }
  .tiles .step-option label {
    display: grid;
    grid-template-columns: 16px minmax(0, 1fr);
    gap: 4px 8px;
    min-height: 44px;
    width: auto;
    padding: 8px 12px;
    font-weight: 650;
    align-content: center;
  }
  .tiles .step-option label::after { position: absolute; inset: 0; border-radius: inherit; content: ''; }
  .tiles .step-option input {
    appearance: none;
    position: absolute;
    z-index: 1;
    inset: 0 0 auto;
    width: 100%;
    height: 44px;
    opacity: 0;
    margin: 0;
    cursor: inherit;
  }
  .tiles .step-option label:has(input:disabled) { color: var(--muted); }
  .tiles .step-option:focus-within { outline: none; }
  .tiles .step-option:has(input:focus-visible) { outline: 2px solid var(--focus, var(--gold)); }
  .selection-indicator {
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    border: 1px solid var(--border);
    border-radius: 4px;
    color: var(--gold);
    font: 700 12px/1 system-ui;
  }
  input:checked + .selection-indicator { border-color: var(--gold); }
  .tiles .option-problem { margin: 0 12px 4px; }
  .option-actions { position: relative; z-index: 2; justify-self: start; margin: 0 8px 4px; }
  .option-actions:empty, .tiles .card-options:empty { display: none; }
  .tiles > button { margin-block-start: 8px; }
</style>
