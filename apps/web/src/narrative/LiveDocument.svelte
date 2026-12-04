<script lang="ts">
  import { campaignDate } from '../campaigns/api';
  import { updateReceipt, message } from './api';
  import { observeReading } from './reading';
  import LiveSequence from './LiveSequence.svelte';
  import DocumentReader from './DocumentReader.svelte';
  import { type Publication } from './model';
  let {
    campaignId,
    epoch,
    publication,
    revision = 0,
    acknowledge = true,
    active = true,
  }: {
    campaignId: string;
    epoch: string;
    publication: Publication | null;
    revision?: number;
    acknowledge?: boolean;
    active?: boolean;
  } = $props();
  let section = $state<HTMLElement>(),
    failure = $state('');
  $effect(() => {
    const node = section,
      p = publication,
      shouldRead = acknowledge && active,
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
    {#if publication.content.sequence && publication.playbacks?.[0]}
      {#key publication.playbacks[0].id}<LiveSequence
          {active}
          {campaignId}
          {epoch}
          {publication}
          playback={publication.playbacks[0]}
        />{/key}
    {:else}<DocumentReader {campaignId} content={publication.content} {revision} />{/if}
  {:else}
    <p class="n-waiting">In attesa della diretta</p>
  {/if}
  {#if failure}<p class="campaign-problem" role="alert">{failure}</p>{/if}
</section>
