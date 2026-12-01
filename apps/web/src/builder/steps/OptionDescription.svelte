<script lang="ts">
  import type { ChoiceOption } from '../api';
  import EntryDetails from './EntryDetails.svelte';
  import ProgressionPreview from './ProgressionPreview.svelte';

  let {campaignId, catalogRevision, option, progress, compact = false}: {
    campaignId: string;
    catalogRevision?: number;
    option: ChoiceOption;
    compact?: boolean;
    progress?: {classLevel: number; unlock: number};
  } = $props();
  let open = $state(false);
</script>

{#if option.entry}
  <details class:compact ontoggle={(event) => open = event.currentTarget.open}>
    <summary>{progress ? 'Descrizione e progressione' : 'Descrizione'}</summary>
    {#if open}
      {#if progress}
        <ProgressionPreview {campaignId} {catalogRevision} reference={option.entry} classLevel={progress.classLevel} unlock={progress.unlock} />
      {:else}
        <EntryDetails {campaignId} {catalogRevision} reference={option.entry} />
      {/if}
    {/if}
  </details>
{/if}

<style>
  details { margin-inline-start: 1.7rem; }
  details.compact { margin-inline-start: 0; }
  .compact summary { padding: .3rem .1rem; }
  summary { color: var(--gold); cursor: pointer; }
</style>
