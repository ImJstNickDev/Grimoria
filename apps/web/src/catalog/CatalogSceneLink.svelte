<script lang="ts">
  import { readSceneBranches, type CombatSceneContext } from '../combat/api';
  import type { CatalogItem } from './api';

  let { campaignId, entry, revision, onOpen }: {
    campaignId: string; entry: CatalogItem; revision: number;
    onOpen: (scene: CombatSceneContext) => void;
  } = $props();
  let available = $state.raw<CombatSceneContext>();

  $effect(() => {
    const source = {releaseId: entry.releaseId, entryId: entry.id, revision: entry.revision};
    const sourceName = entry.name;
    void revision;
    available = undefined;
    const request = new AbortController();
    void readSceneBranches(campaignId, source, request.signal).then(result => {
      if (!request.signal.aborted && result.branches.length) {
        available = {source, sourceName, encounterId: result.encounterId};
      }
    }).catch(() => {
      if (!request.signal.aborted) available = undefined;
    });
    return () => request.abort();
  });
</script>

{#if available}
  <div class="catalog-actions">
    <button class="shell-button" type="button" onclick={() => { if (available) onOpen(available); }}>
      Rami della scena in Combattimento
    </button>
  </div>
{/if}
