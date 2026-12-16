<script lang="ts">
  import { tick } from 'svelte';
  import CatalogBrowse from './CatalogBrowse.svelte';
  import ReleaseLock from './ReleaseLock.svelte';
  import Homebrew from './homebrew/Homebrew.svelte';
  import type { CatalogItem, EntryTarget } from './api';
  import type { CombatSceneContext } from '../combat/api';
  import type { DuplicateOrigin } from './homebrew/model';
  import './catalog.css';

  let { campaignId, canManage, canPublishInstance = false, revision = 0, onOpenCharacter,
    onOpenCombatScene, sceneRevision = 0 }: {
    campaignId: string;
    canManage: boolean;
    canPublishInstance?: boolean;
    revision?: number;
    onOpenCharacter?: (id: string) => void;
    onOpenCombatScene?: (scene: CombatSceneContext) => void;
    sceneRevision?: number;
  } = $props();

  type View = 'browse' | 'manuals' | 'homebrew';
  let view = $state<View>('browse');
  let visitedManuals = $state(false);
  let visitedHomebrew = $state(false);
  let target = $state<EntryTarget>();
  let duplicateOrigin = $state<DuplicateOrigin>();
  let refresh = $state(0);
  let returningToDiff = $state(false);
  let manualsButton = $state<HTMLButtonElement>();
  let referenceButton: HTMLButtonElement | undefined;

  const visibleView = $derived(canManage ? view : 'browse');
  const catalogRevision = $derived(revision + refresh);

  function navigate(next: View) {
    view = next;
    if (next === 'manuals') visitedManuals = true;
    if (next === 'homebrew') visitedHomebrew = true;
  }

  function refreshCatalog() {
    refresh += 1;
  }

  function openReference(reference: EntryTarget, button: HTMLButtonElement) {
    referenceButton = button;
    returningToDiff = true;
    target = reference;
    navigate('browse');
  }

  async function returnToDiff() {
    returningToDiff = false;
    navigate('manuals');
    await tick();
    (referenceButton?.isConnected ? referenceButton : manualsButton)?.focus();
    referenceButton = undefined;
  }

  function duplicate(entry: CatalogItem) {
    duplicateOrigin = {
      entryId: entry.id, releaseId: entry.releaseId, name: entry.name, kind: entry.kind,
    };
    navigate('homebrew');
  }
</script>

<div class="catalog">
  {#if canManage}
    <nav class="catalog-subnav" aria-label="Navigazione del Compendium">
      <button type="button" class="shell-button" aria-current={visibleView === 'browse' ? 'page' : undefined}
        onclick={() => navigate('browse')}>Consulta</button>
      <button type="button" class="shell-button" aria-current={visibleView === 'manuals' ? 'page' : undefined}
        bind:this={manualsButton} onclick={() => navigate('manuals')}>Manuali</button>
      <button type="button" class="shell-button" aria-current={visibleView === 'homebrew' ? 'page' : undefined}
        onclick={() => navigate('homebrew')}>Homebrew</button>
    </nav>
  {/if}
  {#key `${campaignId}:${canManage}`}
    <div hidden={visibleView !== 'browse'}>
      <CatalogBrowse {campaignId} bind:target revision={catalogRevision}
        onOpenCombatScene={canManage && visibleView === 'browse' ? onOpenCombatScene : undefined} {sceneRevision}
        onDuplicate={canManage ? duplicate : undefined}
        onBack={canManage && returningToDiff ? returnToDiff : undefined} />
    </div>
    {#if canManage && visitedManuals}
      <div hidden={visibleView !== 'manuals'}>
        <ReleaseLock {campaignId} revision={catalogRevision} onUpdated={refreshCatalog} onReference={openReference} {onOpenCharacter} />
      </div>
    {/if}
    {#if canManage && visitedHomebrew}
      <div hidden={visibleView !== 'homebrew'}>
        <Homebrew {campaignId} {canPublishInstance} {duplicateOrigin} revision={catalogRevision} onPublished={refreshCatalog}
          onDuplicateHandled={() => { duplicateOrigin = undefined; }} />
      </div>
    {/if}
  {/key}
</div>
