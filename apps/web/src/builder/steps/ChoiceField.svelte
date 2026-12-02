<script module lang="ts">
  export function choiceFieldCard(opener: HTMLButtonElement) {
    return opener.closest<HTMLElement>('.step-option');
  }
</script>

<script lang="ts">
  import { tick, type Snippet } from 'svelte';
  import { diagnosticLabel } from '../labels';
  import type { BuildInput, ChoiceOption, ChoiceView } from '../api';

  let {choice, input, onChange, disabled = false, pending = false, optionBody, optionDetail, optionNote,
    optionHasPreview, compact = false, hideUnavailable = false, keepAtCapacity, confirmed}: {
    choice: ChoiceView;
    input: BuildInput;
    onChange: (value: BuildInput) => void;
    disabled?: boolean;
    pending?: boolean;
    compact?: boolean;
    hideUnavailable?: boolean;
    keepAtCapacity?: (option: ChoiceOption) => boolean;
    confirmed?: readonly string[];
    optionBody?: Snippet<[ChoiceOption]>;
    optionDetail?: Snippet<[ChoiceOption, string]>;
    optionNote?: Snippet<[ChoiceOption]>;
    optionHasPreview?: (option: ChoiceOption) => boolean;
  } = $props();

  const uid = $props.id();
  let field = $state<HTMLFieldSetElement>();
  let count = $state<HTMLParagraphElement>();
  const selected = $derived(input.choices[choice.id] ?? []);
  const full = $derived(choice.max !== 1 && selected.length >= choice.max);
  const visible = $derived(compact || hideUnavailable ? choice.options.filter(option =>
    selected.includes(option.id) || (option.available && (!compact || !full || keepAtCapacity?.(option)))) : choice.options);
  const canReplace = $derived(compact && full && selected.length > 0 &&
    visible.some(option => option.available && !selected.includes(option.id)));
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

<fieldset class="step-choices" class:compact {disabled}
  aria-busy={pending} aria-describedby={uid + '-count'} bind:this={field}>
  <legend>{choice.label}</legend>
  <p id={uid + '-count'} class="campaign-muted" aria-live="polite" tabindex="-1" bind:this={count}>
    {#if choice.min === choice.max}{acceptedCount} di {choice.max} {choice.max === 1 ? 'scelta' : 'scelte'}{confirmed === undefined ? '' : choice.max === 1 ? ' confermata' : ' confermate'}
    {:else}{acceptedCount} {confirmed === undefined ? 'selezionate' : 'confermate'} · da {choice.min} a {choice.max}{/if}{#if canReplace}. Deseleziona un’opzione per sceglierne un’altra.{/if}
  </p>
  {#if !compact && needsReview && !pending}<p class="campaign-problem">Rivedi le opzioni che richiedono una nuova selezione.</p>{/if}
  <div class="card-options" class:with-details={Boolean(optionDetail)}>
    {#each visible as option, index (option.id)}
      {@const checked = selected.includes(option.id)}
      {@const invalid = compact && checked && !pending && confirmed !== undefined && !confirmed.includes(option.id)}
      {@const labelId = `${uid}-option-${index}`}
      {@const previewId = labelId + '-preview'}
      <div class="step-option" class:invalid>
        <label>
          <input type={!compact && choice.min === 1 && choice.max === 1 ? 'radio' : 'checkbox'}
            name={uid} {checked} aria-disabled={pending || undefined} aria-invalid={invalid || undefined}
            aria-labelledby={labelId}
            aria-describedby={optionHasPreview?.(option) ? previewId : undefined}
            onclick={(event) => { if (pending) event.preventDefault(); }}
            onkeydown={(event) => {
              if (pending && [' ', 'ArrowDown', 'ArrowUp', 'ArrowLeft', 'ArrowRight'].includes(event.key)) event.preventDefault();
            }}
            disabled={!checked && (!option.available || full)}
            onchange={(event) => toggle(option, event.currentTarget.checked)} />
          <span id={labelId}>{option.name}</span>
          {@render optionNote?.(option)}
          {#if checked}<small class="option-selected" aria-hidden="true">{invalid ? 'Da rivedere' : 'Selezionata'}</small>{/if}
        </label>
        {#if optionDetail}<div class="option-actions">{@render optionDetail(option, previewId)}</div>{/if}
        {#if !compact && !option.available && option.issues.length}
          <small class="option-problem campaign-muted">{[...new Set(option.issues.map(diagnosticLabel))].join(' · ')}</small>
        {/if}
        {#if optionBody}<div class="option-body">{@render optionBody(option)}</div>{/if}
      </div>
    {/each}
  </div>
  {#if missing.length}
    {#if !compact}<p class="campaign-problem">Una scelta precedente richiede una nuova selezione.</p>{/if}
    <button type="button" aria-disabled={pending || undefined} onclick={() => update(selected.filter(id => !missing.includes(id)))}>Rimuovi scelte non disponibili</button>
  {/if}
</fieldset>

<style>
  .step-choices { border: 0; padding: 0; margin: .55rem 0 1rem; min-width: 0; }
  legend { font-weight: 650; }
  .step-choices > p { margin: .15rem 0 .45rem; }
  .card-options {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(100%, 10rem), 1fr));
    gap: 8px;
  }
  .card-options.with-details { grid-template-columns: repeat(auto-fill, minmax(min(100%, 13rem), 1fr)); }
  .step-option {
    display: flex;
    flex-wrap: wrap;
    align-content: start;
    align-items: center;
    position: relative;
    min-width: 0;
    padding-inline: 12px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--surface);
    overflow-wrap: break-word;
  }
  .step-option:has(input:checked) {
    border-color: var(--gold);
    background: color-mix(in srgb, var(--gold) 9%, var(--surface));
  }
  .step-option.invalid { border-color: var(--danger, #eb9191); }
  .step-option:has(input:focus-visible) {
    outline: 2px solid var(--focus, var(--gold));
    outline-offset: 2px;
  }
  .step-option label {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    align-content: center;
    flex: 1 1 7.5rem;
    min-width: 0;
    min-height: 44px;
    padding-block: 4px;
    font-weight: 650;
    cursor: pointer;
  }
  .step-option label::after { position: absolute; z-index: 1; inset: 0; border-radius: inherit; content: ''; }
  .step-option label:has(input:disabled) { color: var(--muted); cursor: default; }
  .step-option input {
    position: absolute;
    inline-size: 1px;
    block-size: 1px;
    margin: 0;
    clip-path: inset(50%);
  }
  .option-selected { color: var(--gold); font-size: .75rem; }
  .invalid .option-selected { color: var(--danger, #eb9191); }
  .option-actions { margin-inline-start: 4px; }
  .option-actions :global([aria-haspopup='dialog']) { position: relative; z-index: 2; }
  .option-problem, .option-body { flex: 1 1 100%; padding-block-end: 8px; }
  .option-actions:empty, .option-body:empty, .card-options:empty { display: none; }
  .compact > button { margin-block-start: 8px; }
</style>
