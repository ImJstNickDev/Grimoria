<script lang="ts">
  import { isGraphShape } from './engine/graph';
  import LocalSequence from './LocalSequence.svelte';
  import { tick } from 'svelte';
  import DocumentReader from './DocumentReader.svelte';
  import { renderBackstory } from '../builder/profile-markdown';
  import { campaignPath } from '../campaigns/api';
  import { readEntry, type CatalogDetail } from '../catalog/api';
  import Icon from '../ui/Icon.svelte';
  import { read, message, updateReceipt } from './api';
  import { observeReading } from './reading';
  import { contentKinds, type Content, type Reference, type Publication } from './model';
  let {
    campaignId,
    content,
    revision = 0,
    citedPublication,
  }: {
    campaignId: string;
    content: Content;
    revision?: number;
    citedPublication?: Publication;
  } = $props();
  let article = $state<HTMLElement>();
  let receiptError = $state('');
  $effect(() => {
    const node = article,
      cited = citedPublication,
      id = campaignId;
    receiptError = '';
    if (!node || !cited?.receipt || cited.receipt.readAt) return;
    return observeReading(
      node,
      () => updateReceipt(id, cited.id, { state: 'read' }),
      (err) => (receiptError = message(err)),
    );
  });
  let selected = $state<Reference>();
  let catalog = $state<CatalogDetail>();
  let publication = $state<Publication>();
  let failure = $state('');
  let panel = $state<HTMLElement>();
  let opener: HTMLElement | undefined;
  $effect(() => {
    const target = selected;
    void revision;
    void content;
    const controller = new AbortController();
    catalog = undefined;
    publication = undefined;
    failure = '';
    if (
      target &&
      content.references.some(
        (r) =>
          r.type === target.type &&
          (r.type === 'publication' && target.type === 'publication'
            ? r.publicationId === target.publicationId
            : r.type === 'compendium' &&
              target.type === 'compendium' &&
              r.entryId === target.entryId &&
              r.releaseId === target.releaseId &&
              r.revision === target.revision),
      )
    ) {
      const job =
        target.type === 'compendium'
          ? readEntry(campaignId, target, undefined, controller.signal).then((result) => {
              if (!controller.signal.aborted) catalog = result;
            })
          : read<Publication>(
              campaignId,
              '/inventory/' + encodeURIComponent(target.publicationId),
              controller.signal,
            ).then((result) => {
              if (!controller.signal.aborted) publication = result;
            });
      void job.catch((err) => {
        if (!controller.signal.aborted) failure = message(err);
      });
    }
    return () => controller.abort();
  });
  async function openReference(ref: Reference, button: HTMLElement) {
    opener = button;
    selected = ref;
    await tick();
    panel?.focus();
  }
  function closeReference() {
    selected = undefined;
    opener?.focus({ preventScroll: true });
  }
</script>

<article class="n-document" bind:this={article} aria-label={content.title || 'Anteprima del documento'}>
  <header>
    <span class="n-meta">{contentKinds[content.kind]}</span>
    <h2>{content.title || 'Senza titolo'}</h2>
  </header>
  {#if content.kind === 'experience' && isGraphShape(content.experience)}
    <p class="n-meta">{content.experience.nodes.length} {content.experience.nodes.length === 1 ? 'blocco' : 'blocchi'} · Registro v{content.experience.registryVersion}</p>
  {/if}
  {#if content.kind === 'sequence' && content.sequence}<LocalSequence
      {campaignId}
      sequence={content.sequence}
    />{/if}
  {#if content.markdown}
    {#if content.kind === 'text'}<div class="n-prose n-plain">{content.markdown}</div>
    {:else}<div class="n-prose">{@html renderBackstory(content.markdown)}</div>{/if}
  {/if}
  {#if content.kind !== 'sequence' && content.assets.length}
    <div class="n-media" class:n-gallery={content.kind === 'gallery'}>
      {#each content.assets as asset (asset.id)}
        {@const url = '/api/v1' + campaignPath(campaignId) + '/assets/' + encodeURIComponent(asset.id) + '/content'}
        {#if asset.mediaType.startsWith('image/')}
          <figure>
            <a href={url} target="_blank" rel="noreferrer"><img src={url} alt={asset.name} /></a>
            <figcaption>{asset.name}</figcaption>
          </figure>
        {:else}<a class="n-file" href={url} target="_blank" rel="noreferrer">
            <Icon name="book-open" /><span>{asset.name}</span><Icon name="download" />
          </a>{/if}
      {/each}
    </div>
  {/if}
  {#if content.references.length}
    <section class="n-references" aria-label="Riferimenti">
      <h3>Riferimenti</h3>
      {#each content.references as ref}<button
          type="button"
          class="n-link"
          onclick={(e) => openReference(ref, e.currentTarget)}
        >
          <Icon name="book-open" />{ref.title ?? 'Apri riferimento'}
        </button>{/each}
    </section>
  {/if}
  {#if selected}
    <section class="n-ref-detail" tabindex="-1" bind:this={panel}>
      <button class="n-link" type="button" onclick={closeReference}>
        <Icon name="arrow-left" />Chiudi riferimento
      </button>
      {#if catalog}<h3>{catalog.name}</h3>
        <div class="n-prose">{@html renderBackstory(catalog.description)}</div>
      {:else if publication}<DocumentReader
          {campaignId}
          content={publication.content}
          citedPublication={publication}
          {revision}
        />
      {:else if failure}<p class="campaign-problem" role="alert">{failure}</p>
      {:else}<p role="status">Apertura del riferimento…</p>{/if}
    </section>
  {/if}
  {#if receiptError}<p class="campaign-problem" role="alert">{receiptError}</p>{/if}
</article>
