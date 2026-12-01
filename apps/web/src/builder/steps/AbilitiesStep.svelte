<script lang="ts">
  import AbilityScores from '../AbilityScores.svelte';
  import { catalogName } from '../api';
  import type { ChoiceView } from '../api';
  import { abilityChoiceLabel, diagnosticLabel } from '../labels';
  import type { StepProps } from '../step-types';
  import ChoiceField from './ChoiceField.svelte';

  let {input, evaluation, options, disabled, pending = false, onChange}: StepProps = $props();
  const formId = $props.id();
  const choices = $derived((evaluation?.choices ?? []).filter(choice => choice.step === 'abilities').map(choice => ({
    ...choice,
    label: /^ability(?:[- ]|$)/i.test(choice.label) ? 'Aumenti di caratteristica' : choice.label,
    options: choice.options.map(option => ({...option, name: abilityChoiceLabel(option)})),
  })));

  function selectOption(choice: ChoiceView, select: HTMLSelectElement) {
    const optionId = select.value;
    if (pending || disabled || (optionId && !choice.options.some(option => option.id === optionId && option.available))) {
      select.value = input.choices[choice.id]?.[0] ?? '';
      return;
    }
    onChange({...input, choices: {...input.choices, [choice.id]: optionId ? [optionId] : []}});
  }
</script>

<AbilityScores value={input.abilities} {evaluation} {options} {disabled} {pending}
  onChange={(abilities) => onChange({...input, abilities})}>
  {#snippet children(tableId)}
    {#if choices.length}
      <section class="allocations" aria-label="Aumenti di caratteristica" aria-controls={tableId}>
        {#each choices as choice (choice.id)}
          {#if choice.max === 1 && choice.options.length > 12}
            {@const selected = input.choices[choice.id]?.[0] ?? ''}
            {@const current = choice.options.find(option => option.id === selected)}
            {@const fieldId = `${formId}-${choice.id}`}
            <div class="campaign-form allocation">
              <label for={fieldId}>{choice.label} · {catalogName(choice.source, options)}</label>
              <select id={fieldId} value={selected} {disabled} aria-disabled={pending || undefined} aria-controls={tableId}
                aria-describedby={current?.available === false && current.issues.length ? fieldId + '-error' : undefined}
                onchange={(event) => selectOption(choice, event.currentTarget)}>
                <option value="">Scegli una combinazione</option>
                {#if selected && !current}<option value={selected} disabled>Scelta precedente da rivedere</option>{/if}
                {#each choice.options as option (option.id)}
                  <option value={option.id} disabled={!option.available}>{option.name}</option>
                {/each}
              </select>
              {#if current && !current.available && current.issues.length}
                <small id={fieldId + '-error'} class="campaign-muted">{[...new Set(current.issues.map(diagnosticLabel))].join(' · ')}</small>
              {/if}
            </div>
          {:else}
            <div class="allocation-group">
              {#if !choice.parentChoiceId}<span class="origin-source">{catalogName(choice.source, options)}</span>{/if}
              <ChoiceField {choice} {input} {onChange} {disabled} {pending} />
            </div>
          {/if}
        {/each}
      </section>
    {/if}
  {/snippet}
</AbilityScores>

<style>
  .allocations { display: grid; gap: .5rem; border-inline-start: 2px solid var(--border); padding-inline-start: .75rem; }
  .allocation { max-width: 27rem; }
  .allocation-group :global(fieldset) { margin: .15rem 0 0; }
  .origin-source { color: var(--muted); font-size: .82rem; }
</style>
