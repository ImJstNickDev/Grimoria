<script lang="ts">
  import { referenceKey, type ChoiceOption } from '../api';
  import BuilderDetails from '../overlays/BuilderDetails.svelte';
  import type { ChoiceEntryReader } from './choice-entry-reader';
  import { choiceFieldCard } from './ChoiceField.svelte';
  import EntryDetails from './EntryDetails.svelte';
  import ProgressionPreview from './ProgressionPreview.svelte';

  let {campaignId, catalogRevision, option, progress, compact = false, dialog = false, description, buttonLabel,
    previewId, previewReader}: {
    campaignId: string;
    catalogRevision?: number;
    option: ChoiceOption;
    compact?: boolean;
    dialog?: boolean;
    description?: string;
    buttonLabel?: string;
    previewId?: string;
    previewReader?: ChoiceEntryReader;
    progress?: {classLevel: number; unlock: number};
  } = $props();
  let open = $state(false);
  let loadedPreview = $state<{identity: string; text: string}>();
  const identity = $derived(option.entry ? referenceKey(option.entry) : '');
  const preview = $derived(previewReader && identity ? (
    loadedPreview?.identity === identity ? loadedPreview.text : option.name
  ) : undefined);

  function loadPreview() {
    if (!previewReader || !option.entry || loadedPreview?.identity === identity) return;
    const key = identity;
    const reader = previewReader;
    void reader.read(option.entry, false).then(entry => {
      if (reader === previewReader && key === identity) loadedPreview = {identity: key, text: entry.description || entry.name};
    }).catch(() => {
      // The dialog reports unavailable entries with its usual retry control.
    });
  }
</script>

{#snippet content()}
  {#if option.entry && progress}
    <ProgressionPreview {campaignId} {catalogRevision} reference={option.entry} classLevel={progress.classLevel} unlock={progress.unlock} />
  {:else if option.entry}
    <EntryDetails {campaignId} {catalogRevision} reference={option.entry} showMetadata={!dialog} readDetails={previewReader?.read} />
  {/if}
  {#if description && description.trim() !== loadedPreview?.text.trim()}
    <p class="option-description">{description}</p>
  {/if}
{/snippet}

{#if dialog && (option.entry || description)}
  <BuilderDetails title={option.name} subtitle={option.sourceName ?? undefined} label={buttonLabel ?? 'Descrizione'}
    {preview} {previewId} anchor={preview ? choiceFieldCard : undefined} previewDelay={220}
    onPreview={previewReader ? loadPreview : undefined} onOpen={previewReader ? loadPreview : undefined}>
    {@render content()}
  </BuilderDetails>
{:else if option.entry}
  <details class:compact ontoggle={(event) => open = event.currentTarget.open}>
    <summary>{progress ? 'Descrizione e progressione' : 'Descrizione'}</summary>
    {#if open}{@render content()}{/if}
  </details>
{/if}

<style>
  details { margin-inline-start: 1.7rem; }
  details.compact { margin-inline-start: 0; }
  .compact summary { padding: .3rem .1rem; }
  summary { color: var(--gold); cursor: pointer; }
  .option-description { margin: 0; white-space: pre-line; line-height: 1.55; }
</style>
