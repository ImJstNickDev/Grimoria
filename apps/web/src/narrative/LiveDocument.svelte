<script lang="ts">
  import { campaignDate } from '../campaigns/api';
  import { updateReceipt, message } from './api';
  import { observeReading } from './reading';
  import DocumentReader from './DocumentReader.svelte';
  import { type Publication } from './model';
  let {
    campaignId,
    epoch,
    publication,
    revision = 0,
    acknowledge = true,
  }: {
    campaignId: string;
    epoch: string;
    publication: Publication | null;
    revision?: number;
    acknowledge?: boolean;
  } = $props();
  let section = $state<HTMLElement>(),
    failure = $state('');
  $effect(() => {
    const node = section,
      p = publication,
      shouldRead = acknowledge,
      id = campaignId;
    failure = '';
    if (!node || !p || p.receipt?.readAt || !shouldRead) return;
    return observeReading(
      node,
      () => updateReceipt(id, p.id, { state: 'read' }),
      (err) => (failure = message(err)),
    );
  });
</script>

<section class="n-live" bind:this={section}>
  {#if publication}
    <p class="n-live-label">
      <span aria-hidden="true"></span>In diretta
      <time datetime={publication.createdAt}>{campaignDate.format(new Date(publication.createdAt))}</time>
    </p>
    <DocumentReader {campaignId} content={publication.content} {revision} />
  {:else}
    <p class="n-waiting">In attesa della diretta</p>
  {/if}
  {#if failure}<p class="campaign-problem" role="alert">{failure}</p>{/if}
</section>
