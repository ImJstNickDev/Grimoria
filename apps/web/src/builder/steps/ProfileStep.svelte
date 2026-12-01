<script lang="ts">
  import { validateTextInput } from '../../ui/text-input';
  import Backstory from '../Backstory.svelte';
  import { profileDetails, profileNotes, type ProfileField } from '../profile';
  import type { StepProps } from '../step-types';

  let {input, disabled, onChange, name, onName}: StepProps & {
    name: string;
    onName: (value: string) => void;
  } = $props();

  const id = $props.id();
  const nameInput = $derived(validateTextInput(name, 100, false));
  const profile = $derived(input.profile ?? {});
  const story = $derived(profile.backstory ?? '');
  const notes = profileNotes.filter(({key}) => key !== 'appearance');
  let showPreview = $state(false);

  function change(field: ProfileField, value: string) {
    onChange({...input, profile: {...profile, [field]: value}}, 'profile');
  }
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
      <label class="shell-field">
        {label}
        <input value={profile[key] ?? ''} maxlength="100" {disabled} oninput={(event) => change(key, event.currentTarget.value)} />
      </label>
    {/each}
  </div>

  <label class="shell-field">
    Aspetto
    <textarea value={profile.appearance ?? ''} rows="3" maxlength="2000" {disabled}
      oninput={(event) => change('appearance', event.currentTarget.value)}></textarea>
  </label>

  <div class="story-editor">
    <div class="story-heading campaign-actions">
      {#if showPreview}
        <span class="shell-field" id={id + '-preview'}>Storia personale</span>
      {:else}
        <label class="shell-field" for={id + '-story'}>Storia personale</label>
      {/if}
      <button type="button" aria-pressed={showPreview} onclick={() => showPreview = !showPreview}>Anteprima</button>
    </div>
    {#if showPreview}
      <div class="story-preview" role="region" aria-labelledby={id + '-preview'}>
        {#if story.trim()}
          <Backstory value={story} />
        {:else}
          <p class="campaign-muted">La storia è vuota.</p>
        {/if}
      </div>
    {:else}
      <textarea id={id + '-story'} value={story} rows="7" maxlength="12000" {disabled} aria-describedby={id + '-markdown'}
        oninput={(event) => change('backstory', event.currentTarget.value)}></textarea>
      <p class="campaign-muted" id={id + '-markdown'}>Markdown con paragrafi, elenchi ed enfasi.</p>
    {/if}
  </div>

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
    gap: .75rem;
  }

  .story-editor {
    display: grid;
    gap: .45rem;
    min-width: 0;
  }

  .story-heading {
    align-items: center;
    justify-content: space-between;
    margin: 0;
  }

  .story-heading button[aria-pressed="true"] {
    color: var(--gold);
    border-color: var(--gold);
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

  .story-preview {
    min-height: 4rem;
    padding: .8rem;
    border: 1px solid var(--border);
    border-radius: .35rem;
    background: var(--raised);
  }
</style>
