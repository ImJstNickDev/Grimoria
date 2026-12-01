<script lang="ts">
  import { tick } from 'svelte';
  import {
    convertMeasure, formatMeasureInput, measureErrors, measureUnits, parseMeasure, unitName,
    type MeasureField, type MeasureUnit, type ProfileMeasure,
  } from '../profile';

  let {field, label, value, locale, disabled, onChange, onValidity}: {
    field: MeasureField;
    label: string;
    value: string | ProfileMeasure | undefined;
    locale: string;
    disabled: boolean;
    onChange: (value: ProfileMeasure | undefined) => void;
    onValidity: (valid: boolean) => void;
  } = $props();

  const id = $props.id();
  const units = $derived(measureUnits[field]);
  const unitLabel = $derived(field === 'height' ? 'Unità dell’altezza' : 'Unità del peso');
  const measurement = $derived(typeof value === 'object' ? value : undefined);
  const legacy = $derived(typeof value === 'string' ? value : undefined);
  let preferredUnit = $state<MeasureUnit>();
  let converting = $state(false);
  let raw = $state<string>();
  let invalid = $state(false);
  let input = $state<HTMLInputElement>();
  const unit = $derived(measurement?.unit ?? preferredUnit ?? units[0]);
  const displayed = $derived(raw ?? (measurement ? formatMeasureInput(measurement.value, locale) : ''));

  function setInvalid(next: boolean) {
    invalid = next;
    onValidity(!next);
  }

  function enterValue(text: string) {
    raw = text;
    const number = parseMeasure(text, field, locale);
    setInvalid(number === null);
    if (number === null) return;
    if (number !== undefined) onChange({value: number, unit});
    else if (legacy === undefined) onChange(undefined);
  }

  function selectUnit(event: Event & {currentTarget: HTMLSelectElement}) {
    const next = event.currentTarget.value as MeasureUnit;
    if (measurement) {
      const converted = convertMeasure(measurement, next);
      if (!Number.isFinite(converted.value) || converted.value === 0) {
        event.currentTarget.value = unit;
        return;
      }
      raw = undefined;
      onChange(converted);
    }
    preferredUnit = next;
  }

  async function startConversion() {
    converting = true;
    await tick();
    input?.focus({preventScroll: true});
  }

  function cancelConversion() {
    converting = false;
    raw = undefined;
    preferredUnit = undefined;
    setInvalid(false);
  }
</script>

{#if legacy !== undefined && !converting}
  <div class="legacy-measure">
    <p id={id + '-legacy'}>{label}</p>
    <p class="legacy-value">{legacy}</p>
    <div class="campaign-actions">
      <button type="button" aria-describedby={id + '-legacy'} {disabled} onclick={startConversion}>Usa una misura</button>
      <button type="button" aria-describedby={id + '-legacy'} {disabled} onclick={() => onChange(undefined)}>Rimuovi testo</button>
    </div>
  </div>
{:else}
  <div class="measure">
    <label class="shell-field" for={id}>{label}</label>
    <div class="measure-input shell-field">
      <input {id} bind:this={input} value={displayed} {disabled} inputmode={field === 'age' ? 'numeric' : 'decimal'}
        autocomplete="off" data-op-ignore aria-invalid={invalid}
        aria-describedby={[units.length === 1 ? id + '-unit' : '', invalid ? id + '-error' : ''].filter(Boolean).join(' ') || undefined}
        oninput={(event) => enterValue(event.currentTarget.value)}
        onblur={() => { if (!invalid) raw = undefined; }} />
      {#if units.length === 1}
        <span id={id + '-unit'}>{unitName(unit, locale)}</span>
      {:else}
        <select value={unit} aria-label={unitLabel} disabled={disabled || invalid} onchange={selectUnit}>
          {#each units as option (option)}
            <option value={option}>{unitName(option, locale)}</option>
          {/each}
        </select>
      {/if}
    </div>
    {#if invalid}
      <p class="campaign-problem" role="alert" id={id + '-error'}>{measureErrors[field]}</p>
    {/if}
    {#if legacy !== undefined}
      <div class="campaign-actions">
        <button type="button" {disabled} onclick={cancelConversion}>Mantieni il testo</button>
      </div>
    {/if}
  </div>
{/if}

<style>
  .measure,
  .legacy-measure {
    display: grid;
    align-content: start;
    gap: .35rem;
    min-width: 0;
  }

  p {
    margin: 0;
  }

  .legacy-value {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .measure-input {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: .35rem;
    align-items: center;
  }

  .measure-input span {
    align-self: stretch;
    display: grid;
    place-items: center;
    padding-inline: .5rem;
    color: var(--muted);
  }

  .measure-input input,
  .measure-input select {
    inline-size: 100%;
    min-inline-size: 0;
  }

  .campaign-actions {
    margin: 0;
  }
</style>
