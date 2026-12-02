<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { backstoryLabel, backstoryLimit } from '../profile';
  import type { createBackstoryEditor } from '../profile-editor';
  import Backstory from '../Backstory.svelte';
  import { editBackstory, type BackstoryCommand } from '../profile-markdown';

  let {value, disabled, onChange}: {
    value: string;
    disabled: boolean;
    onChange: (value: string) => void;
  } = $props();

  const id = $props.id();
  const commands: {id: BackstoryCommand; label: string}[] = [
    {id: 'heading', label: 'Titolo'},
    {id: 'strong', label: 'Grassetto'},
    {id: 'emphasis', label: 'Corsivo'},
    {id: 'list', label: 'Elenco'},
  ];
  let showPreview = $state(false);
  let editor = $state<HTMLTextAreaElement>();
  let story = $state<HTMLDivElement>();
  let host = $state<HTMLDivElement>();
  let enhanced = $state<ReturnType<typeof createBackstoryEditor>>();
  let factory: typeof createBackstoryEditor | undefined;
  let mounted = false;
  let requested = false;
  let observer: IntersectionObserver | undefined;
  let formatting = false;
  let toggle = $state<HTMLButtonElement>();
  let selection: {start: number; end: number; direction: HTMLTextAreaElement['selectionDirection']; scroll: number} | undefined;

  function activateEditor() {
    // Defer replacement while the textarea owns the keyboard or preview is open.
    if (!factory || !host || enhanced || showPreview || formatting || editor?.matches(':focus')) return;
    const fallback = editor;
    const next = factory({
      parent: host,
      value,
      disabled,
      inputId: id + '-story',
      headingId: id + '-heading',
      onChange: (value) => onChange(value),
    });
    if (fallback) {
      const backward = fallback.selectionDirection === 'backward';
      const anchor = backward ? fallback.selectionEnd : fallback.selectionStart;
      const head = backward ? fallback.selectionStart : fallback.selectionEnd;
      next.view.dispatch({selection: {anchor, head}});
      const scroll = fallback.scrollTop;
      if (scroll) void tick().then(() => { next.view.scrollDOM.scrollTop = scroll; });
    }
    enhanced = next;
  }

  function requestEditor() {
    if (!mounted || requested) return;
    requested = true;
    observer?.disconnect();
    void import('../profile-editor').then(({createBackstoryEditor}) => {
      if (!mounted) return;
      factory = createBackstoryEditor;
      activateEditor();
    }).catch(() => {
      // The native editor supports the same tools when its optional enhancement is unavailable.
    });
  }

  onMount(() => {
    mounted = true;
    if (story && typeof IntersectionObserver !== 'undefined') {
      observer = new IntersectionObserver(([entry]) => {
        if (entry?.isIntersecting) requestEditor();
      });
      observer.observe(story);
    } else {
      requestEditor();
    }
    return () => {
      mounted = false;
      observer?.disconnect();
      enhanced?.view.destroy();
    };
  });

  $effect(() => {
    enhanced?.setValue(value);
    enhanced?.setDisabled(disabled);
  });

  async function preview() {
    if (!showPreview) {
      if (editor) {
        selection = {start: editor.selectionStart, end: editor.selectionEnd, direction: editor.selectionDirection, scroll: editor.scrollTop};
      }
      showPreview = true;
      toggle?.focus({preventScroll: true});
      return;
    }

    showPreview = false;
    await tick();
    if (disabled) return;
    if (enhanced) {
      enhanced.view.focus();
    } else if (editor) {
      editor.focus({preventScroll: true});
      if (selection) {
        editor.setSelectionRange(selection.start, selection.end, selection.direction);
        editor.scrollTop = selection.scroll;
      }
    }
  }

  async function format(command: BackstoryCommand) {
    if (enhanced) {
      enhanced.format(command);
      return;
    }
    const input = editor;
    if (!input) return;
    const {value: next, start, end} = editBackstory(input.value, input.selectionStart, input.selectionEnd, command);
    if (next.length > backstoryLimit) return;
    formatting = true;
    try {
      onChange(next);
      await tick();
      input.focus({preventScroll: true});
      input.setSelectionRange(start, end);
    } finally {
      formatting = false;
    }
  }
</script>

<div class="story-editor" bind:this={story} onfocusin={requestEditor}>
  <div class="story-heading campaign-actions">
    {#if showPreview || enhanced}
      <span id={id + '-heading'}>{backstoryLabel}</span>
    {:else}
      <label id={id + '-heading'} for={id + '-story'}>{backstoryLabel}</label>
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
    <div class="story-code" bind:this={host} hidden={!enhanced || showPreview}></div>
    {#if !enhanced}
      <textarea id={id + '-story'} hidden={showPreview} bind:this={editor}
        {value} maxlength={backstoryLimit} {disabled} oninput={(event) => onChange(event.currentTarget.value)}
        onblur={activateEditor}></textarea>
    {/if}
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

  .story-heading :is(span, label) {
    font: 1.35rem/1.2 var(--heading);
  }

  .story-heading button[aria-pressed="true"] {
    color: var(--on-selection);
    border-color: var(--selection);
    background: var(--selection);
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
  .story-code,
  .story-preview {
    box-sizing: border-box;
    inline-size: 100%;
    block-size: 100%;
    overflow: auto;
    padding: .65rem;
    border: 1px solid var(--border-strong);
    border-radius: .2rem;
    color: var(--ink);
  }

  textarea,
  .story-code {
    background: var(--bg);
    font: 1rem/1.5 var(--sans);
  }

  textarea {
    resize: none;
  }

  .story-code {
    padding: 0;
  }

  .story-code:focus-within {
    outline: 2px solid var(--focus);
    outline-offset: 3px;
  }

  .story-code :global(.cm-editor) {
    block-size: 100%;
  }

  .story-code :global(.cm-editor.cm-focused) {
    outline: none;
  }

  .story-code :global(.cm-scroller) {
    font: inherit;
  }

  .story-code :global(.cm-content) {
    padding-block: .65rem;
    caret-color: var(--ink);
  }

  .story-code :global(.cm-line) {
    padding-inline: .65rem;
  }

  .story-preview {
    background: var(--raised);
  }

  .story-preview p {
    margin: 0;
  }
</style>
