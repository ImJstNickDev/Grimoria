<script lang="ts">
  import { validateTextInput } from '../../ui/text-input';
  import { onDestroy } from 'svelte';
  import { alignmentName, alignments, profileDetails, profileLocale, profileNotes, type CharacterProfile, type MeasureField } from '../profile';
  import BackstoryEditor from './BackstoryEditor.svelte';
  import ProfileMeasureInput from './ProfileMeasureInput.svelte';
  import type { StepProps } from '../step-types';

  let {input, disabled, onChange, name, onName, onValidity}: StepProps & {
    name: string;
    onName: (value: string) => void;
    onValidity?: (valid: boolean) => void;
  } = $props();

  const id = $props.id();
  const nameInput = $derived(validateTextInput(name, 100, false));
  const profile = $derived(input.profile ?? {});
  const locale = profileLocale();
  const alignment = $derived(profile.alignment);
  const alignmentCodes = Object.keys(alignments) as (keyof typeof alignments)[];
  const invalidMeasures = new Set<MeasureField>();
  let customAlignment = $state(false);
  const showCustomAlignment = $derived(typeof alignment === 'string' || (alignment === undefined && customAlignment));
  const notes = profileNotes.filter(({key}) => key !== 'appearance');

  function change<K extends keyof CharacterProfile>(field: K, value: CharacterProfile[K]) {
    onChange({...input, profile: {...profile, [field]: value}}, 'profile');
  }

  function measureValidity(field: MeasureField, valid: boolean) {
    if (valid) invalidMeasures.delete(field);
    else invalidMeasures.add(field);
    onValidity?.(invalidMeasures.size === 0);
  }

  function changeAlignment(selected: string) {
    customAlignment = selected === 'custom';
    if (customAlignment) {
      if (typeof alignment !== 'string') change('alignment', undefined);
    } else {
      change('alignment', selected ? {code: selected as keyof typeof alignments} : undefined);
    }
  }

  onDestroy(() => onValidity?.(true));
</script>

<fieldset class="profile-editor" aria-label="Identità e profilo">
  <label class="shell-field">
    Nome del personaggio
    <input value={name} {disabled} required autocomplete="off" data-op-ignore
      aria-invalid={Boolean(nameInput.error)} aria-describedby={nameInput.error ? id + '-name-error' : undefined}
      oninput={(event) => onName(event.currentTarget.value)} />
  </label>
  {#if nameInput.error}
    <p id={id + '-name-error'} class="campaign-problem" role="alert">{nameInput.error}</p>
  {/if}

  <p class="campaign-muted">Gli altri campi sono facoltativi.</p>

  <div class="profile-details">
    {#each profileDetails as {key, label} (key)}
      {#if key === 'age' || key === 'height' || key === 'weight'}
        <ProfileMeasureInput field={key} {label} value={profile[key]} {locale} {disabled}
          onChange={(value) => change(key, value)} onValidity={(valid) => measureValidity(key, valid)} />
      {:else if key === 'alignment'}
        <div class="alignment-field">
          <div class="shell-field">
            <label for={id + '-alignment'}>{label}</label>
            <select id={id + '-alignment'} value={showCustomAlignment ? 'custom' : typeof alignment === 'object' ? alignment.code : ''}
              {disabled} onchange={(event) => changeAlignment(event.currentTarget.value)}>
              <option value="">Nessun valore</option>
              {#each alignmentCodes as code (code)}
                <option value={code}>{alignmentName(code, locale)}</option>
              {/each}
              <option value="custom">Testo personalizzato</option>
            </select>
          </div>
          {#if showCustomAlignment}
            <label class="shell-field">
              Testo dell’allineamento
              <input value={typeof alignment === 'string' ? alignment : ''} {disabled} maxlength="100"
                oninput={(event) => change('alignment', event.currentTarget.value || undefined)} />
            </label>
          {/if}
        </div>
      {:else}
        <label class="shell-field">
          {label}
          <input value={profile[key] ?? ''} maxlength="100" {disabled} oninput={(event) => change(key, event.currentTarget.value)} />
        </label>
      {/if}
    {/each}
  </div>

  <label class="shell-field">
    Aspetto
    <textarea value={profile.appearance ?? ''} rows="3" maxlength="2000" {disabled}
      oninput={(event) => change('appearance', event.currentTarget.value)}></textarea>
  </label>

  <BackstoryEditor value={profile.backstory ?? ''} {disabled} onChange={(value) => change('backstory', value)} />

  <div class="profile-details">
    {#each notes as {key, label} (key)}
      <label class="shell-field">
        {label}
        <textarea value={profile[key] ?? ''} rows="3" maxlength="2000" {disabled}
          oninput={(event) => change(key, event.currentTarget.value)}></textarea>
      </label>
    {/each}
  </div>
</fieldset>

<style>
  .profile-editor {
    display: grid;
    gap: .9rem;
    min-width: 0;
    padding: 0;
    margin: 0;
    border: 0;
  }

  .profile-editor p {
    margin: 0;
  }

  .profile-details {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 10rem), 1fr));
    align-items: start;
    gap: .75rem;
  }

  .alignment-field {
    display: grid;
    gap: .35rem;
    min-width: 0;
  }

  .alignment-field select {
    inline-size: 100%;
    min-inline-size: 0;
  }

  textarea {
    min-width: 0;
    width: 100%;
    resize: vertical;
    padding: .55rem .65rem;
    border: 1px solid color-mix(in srgb, var(--border), var(--muted) 30%);
    border-radius: .2rem;
    color: var(--ink);
    background: var(--bg);
    font: 1rem/1.5 var(--sans);
  }
</style>
