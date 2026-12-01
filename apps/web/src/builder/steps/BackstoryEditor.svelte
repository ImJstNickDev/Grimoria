<script lang="ts">
  import { tick } from 'svelte';
  import Backstory from '../Backstory.svelte';
  import { editBackstory, type BackstoryCommand } from '../profile-markdown';

  let {value, disabled, onChange}: {
    value: string;
    disabled: boolean;
    onChange: (value: string) => void;
  } = $props();

  const id = $props.id();
  const limit = 12000;
  const commands: {id: BackstoryCommand; label: string}[] = [
    {id: 'heading', label: 'Titolo'},
    {id: 'strong', label: 'Grassetto'},
    {id: 'emphasis', label: 'Corsivo'},
    {id: 'list', label: 'Elenco'},
  ];
  let showPreview = $state(false);
  let editor = $state<HTMLTextAreaElement>();
  let toggle = $state<HTMLButtonElement>();
  let selection: {start: number; end: number; direction: HTMLTextAreaElement['selectionDirection']; scroll: number} | undefined;

  async function preview() {
    const input = editor;
    if (!input) return;
    if (!showPreview) {
      selection = {start: input.selectionStart, end: input.selectionEnd, direction: input.selectionDirection, scroll: input.scrollTop};
      showPreview = true;
      toggle?.focus({preventScroll: true});
    } else {
      showPreview = false;
      await tick();
      input.focus({preventScroll: true});
      if (selection) {
        input.setSelectionRange(selection.start, selection.end, selection.direction);
        input.scrollTop = selection.scroll;
      }
    }
  }

  async function format(command: BackstoryCommand) {
    const input = editor;
    if (!input) return;
    const {value: next, start, end} = editBackstory(input.value, input.selectionStart, input.selectionEnd, command);
    if (next.length > limit) return;
    onChange(next);
    await tick();
    input.focus({preventScroll: true});
    input.setSelectionRange(start, end);
  }
</script>

<div class="story-editor">
  <div class="story-heading campaign-actions">
    {#if showPreview}
      <span id={id + '-heading'}>Storia personale</span>
    {:else}
      <label id={id + '-heading'} for={id + '-story'}>Storia personale</label>
    {/if}
    <button type="button" bind:this={toggle} aria-pressed={showPreview} aria-controls={id + '-body'} onclick={preview}>
      Anteprima
    </button>
  </div>
  <div class="story-toolbar campaign-actions" role="group" aria-label="Formattazione della storia personale">
    {#each commands as command (command.id)}
      <button type="button" disabled={disabled || showPreview} onclick={() => format(command.id)}>{command.label}</button>
    {/each}
  </div>
  <div id={id + '-body'} class="story-body">
    <textarea id={id + '-story'} hidden={showPreview} bind:this={editor}
      {value} maxlength={limit} {disabled} oninput={(event) => onChange(event.currentTarget.value)}></textarea>
    {#if showPreview}
      <!-- svelte-ignore a11y_no_noninteractive_tabindex (Scrollable preview needs keyboard focus.) -->
      <div class="story-preview" role="region" aria-labelledby={id + '-heading'} tabindex="0">
        {#if value.trim()}
          <Backstory {value} />
        {:else}
          <p class="campaign-muted">La storia è vuota.</p>
        {/if}
      </div>
    {/if}
  </div>
</div>

<style>
  .story-editor {
    display: grid;
    gap: .45rem;
    min-width: 0;
  }

  .story-heading,
  .story-toolbar {
    margin: 0;
  }

  .story-heading {
    align-items: center;
    justify-content: space-between;
  }

  .story-heading button[aria-pressed="true"] {
    color: var(--gold);
    border-color: var(--gold);
  }

  .story-toolbar {
    gap: .3rem;
  }

  .story-toolbar button {
    padding-inline: .55rem;
  }

  .story-body {
    min-width: 0;
    block-size: clamp(11rem, 32vh, 16rem);
  }

  textarea,
  .story-preview {
    box-sizing: border-box;
    inline-size: 100%;
    block-size: 100%;
    overflow: auto;
    padding: .65rem;
    border: 1px solid color-mix(in srgb, var(--border), var(--muted) 30%);
    border-radius: .2rem;
    color: var(--ink);
  }

  textarea {
    resize: none;
    background: var(--bg);
    font: 1rem/1.5 var(--sans);
  }

  .story-preview {
    background: var(--raised);
  }

  .story-preview p {
    margin: 0;
  }
</style>
