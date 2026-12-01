<script lang="ts">
  import type { ChoiceOption } from '../api';
  import EntryDetails from './EntryDetails.svelte';
  import ProgressionPreview from './ProgressionPreview.svelte';

  let {campaignId, catalogRevision, option, progress}: {
    campaignId: string;
    catalogRevision?: number;
    option: ChoiceOption;
    progress?: {classLevel: number; unlock: number};
  } = $props();
  let open = $state(false);
</script>

{#if option.entry}
  <details ontoggle={(event) => open = event.currentTarget.open}>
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
  summary { color: var(--gold); cursor: pointer; }
</style>
