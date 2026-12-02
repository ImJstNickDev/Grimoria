<script lang="ts">
  import { referenceKey, type ChoiceOption } from '../api';
  import BuilderDetails from '../overlays/BuilderDetails.svelte';
  import type { ChoiceEntryReader } from './choice-entry-reader';
  import { choiceFieldCard } from './ChoiceField.svelte';
  import EntryDetails from './EntryDetails.svelte';
  import ProgressionPreview from './ProgressionPreview.svelte';

  let {campaignId, catalogRevision, option, progress, showMetadata = true, description,
    previewId, previewReader}: {
    campaignId: string;
    catalogRevision?: number;
    option: ChoiceOption;
    showMetadata?: boolean;
    description?: string;
    previewId?: string;
    previewReader?: ChoiceEntryReader;
    progress?: {classLevel: number; unlock: number};
  } = $props();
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
    <EntryDetails {campaignId} {catalogRevision} reference={option.entry} {showMetadata} readDetails={previewReader?.read} />
  {/if}
  {#if description && description.trim() !== loadedPreview?.text.trim()}
    <p class="option-description reading-prose">{description}</p>
  {/if}
{/snippet}

{#if option.entry || description}
  <BuilderDetails title={option.name} subtitle={option.sourceName ?? undefined}
    {preview} {previewId} anchor={preview ? choiceFieldCard : undefined} previewDelay={220}
    onPreview={previewReader ? loadPreview : undefined} onOpen={previewReader ? loadPreview : undefined}>
    {@render content()}
  </BuilderDetails>
{/if}

<style>
  .option-description { margin: 0; white-space: pre-line; line-height: 1.55; }
</style>
