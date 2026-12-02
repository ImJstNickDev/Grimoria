<script lang="ts">
  import { authorizedIllustrationUrl, type CatalogDetail } from '../../catalog/api';
  import { sessionInvalidEvent } from '../../ui/api';
  import Icon from '../../ui/Icon.svelte';
  import type { EntryRef } from '../api';
  import BuilderDetails from '../overlays/BuilderDetails.svelte';
  import type { ChoiceEntryReader } from './choice-entry-reader';
  import { choiceFieldCard } from './ChoiceField.svelte';
  import { weaponFacts } from './weapon-choice';

  let {campaignId, reader, previewId, weapon, mastery, title, masteryName}: {
    campaignId: string;
    reader: ChoiceEntryReader;
    previewId: string;
    weapon: EntryRef;
    mastery: EntryRef;
    title: string;
    masteryName: string;
  } = $props();

  let requested = $state(false);
  let retry = $state(0);
  let weaponDetail = $state<CatalogDetail>();
  let masteryDetail = $state<CatalogDetail>();
  let failed = $state(false);
  let image = $state<string>();
  const facts = $derived(weaponDetail ? weaponFacts(weaponDetail) : []);
  const previewFacts = $derived(facts.filter(([label]) => ['Danni', 'Gittata', 'Proprietà'].includes(label))
    .map(([, value]) => value).join(' · '));
  const preview = $derived([`Maestria · ${masteryDetail?.name ?? masteryName}`, masteryDetail?.description]
    .filter(Boolean).join(' · '));

  function load() {
    requested = true;
  }

  $effect(() => {
    if (!requested) return;
    void retry;
    const currentReader = reader;
    let cancelled = false;
    weaponDetail = undefined;
    masteryDetail = undefined;
    failed = false;
    Promise.allSettled([currentReader.read(weapon, true), currentReader.read(mastery, false)])
      .then(([weaponResult, masteryResult]) => {
        if (cancelled || reader !== currentReader) return;
        if (weaponResult.status === 'fulfilled') weaponDetail = weaponResult.value;
        if (masteryResult.status === 'fulfilled') masteryDetail = masteryResult.value;
        failed = weaponResult.status === 'rejected' || masteryResult.status === 'rejected';
      });
    return () => { cancelled = true; };
  });

  $effect(() => {
    const detail = weaponDetail;
    const illustration = detail?.illustrations?.[0];
    const source = detail && illustration ? authorizedIllustrationUrl(campaignId, detail, 0, illustration.url) : undefined;
    image = undefined;
    if (!source) return;
    const controller = new AbortController();
    let url: string | undefined;
    async function readImage(source: string) {
      try {
        const response = await fetch(source, {
          credentials: 'same-origin', cache: 'no-store', redirect: 'error', signal: controller.signal,
        });
        if (controller.signal.aborted) return;
        if (response.status === 401) window.dispatchEvent(new Event(sessionInvalidEvent));
        if (!response.ok || !response.headers.get('Content-Type')?.toLowerCase().startsWith('image/')) return;
        const blob = await response.blob();
        if (!controller.signal.aborted) image = url = URL.createObjectURL(blob);
      } catch {
        // The illustration frame keeps its placeholder when the file is unavailable.
      }
    }
    void readImage(source);
    return () => {
      controller.abort();
      if (url) URL.revokeObjectURL(url);
    };
  });
</script>

{#snippet artwork()}
  <div class="weapon-art" aria-hidden="true">
    {#if image}
      <img src={image} alt="" decoding="async" onerror={() => { image = undefined; }} />
    {:else}
      <span><Icon name="mastery" size={30} /></span>
    {/if}
  </div>
{/snippet}

{#snippet previewMedia()}
  {@render artwork()}
  {#if previewFacts}
    <p class="weapon-caption">{previewFacts}</p>
  {/if}
{/snippet}

<BuilderDetails {title} subtitle={masteryName} {preview} {previewMedia} {previewId}
  anchor={choiceFieldCard} previewDelay={220} onPreview={load} onOpen={load}>
  <div class="weapon-body">
    {@render artwork()}
    {#if facts.length}
      <dl>
        {#each facts as [label, value] (label)}
          <div><dt>{label}</dt><dd>{value}</dd></div>
        {/each}
      </dl>
    {/if}
    {#if masteryDetail?.description}<p class="weapon-description reading-prose" lang={masteryDetail.language}>{masteryDetail.description}</p>{/if}
    {#if failed}
      <p class="campaign-problem" role="status">Alcuni dettagli dal Compendium non sono disponibili.</p>
      <button type="button" class="builder-details-button" onclick={() => retry++}>Riprova</button>
    {:else if !weaponDetail && !masteryDetail}
      <p class="campaign-muted" role="status">Caricamento dei dettagli…</p>
    {/if}
  </div>
</BuilderDetails>

<style>
  .weapon-art {
    display: grid;
    place-items: center;
    width: 100%;
    height: 88px;
    overflow: hidden;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: radial-gradient(ellipse at 50% 20%, color-mix(in srgb, var(--gold) 14%, var(--raised)), var(--raised));
  }
  .weapon-art span { display: grid; color: var(--gold); }
  .weapon-art img { display: block; width: 100%; height: 100%; object-fit: contain; }
  .weapon-caption { margin: 4px 0 0; color: var(--muted); font-size: .85rem; text-align: center; }
  .weapon-body { display: grid; gap: 12px; }
  .weapon-body dl {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 8rem), 1fr));
    gap: 12px;
    margin: 0;
  }
  .weapon-body dt { color: var(--muted); font-size: .85rem; }
  .weapon-body dd, .weapon-body p { margin: 0; }
  .weapon-description { white-space: pre-line; }
  .weapon-body > button { justify-self: start; }
</style>
