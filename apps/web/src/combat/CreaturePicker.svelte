<script lang="ts">
  import { readEntry, readLanguage, searchCatalog, type CatalogItem, type Language } from '../catalog/api';
  import { latestRequest } from '../campaigns/view';
  import Icon from '../ui/Icon.svelte';
  import { combatError } from './api';
  import { defaultVisibility, type CreatureSeed } from './model';
  let { campaignId, onPick }: { campaignId: string; onPick: (seed: CreatureSeed) => void } = $props();
  let query = $state('');
  let kind = $state('creature');
  let offset = $state(0);
  let entries = $state<CatalogItem[]>([]);
  let total = $state(0);
  let loading = $state(true);
  let picking = $state(false);
  let error = $state('');
  let language = $state<Language>('it');
  const pickRequests = latestRequest();

  $effect(() => {
    const controller = new AbortController();
    void readLanguage(campaignId, controller.signal).then(result => language = result.language).catch(() => {});
    return () => { controller.abort(); pickRequests.cancel(); };
  });

  $effect(() => {
    const controller = new AbortController();
    const filters = { q: query, kind, source: '', offset };
    const lang = language;
    loading = true;
    error = '';
    const timer = setTimeout(async () => {
      try {
        const result = await searchCatalog(campaignId, filters, lang, controller.signal);
        if (!controller.signal.aborted) {
          entries = result.items;
          total = result.total;
        }
      } catch (reason) {
        if (!controller.signal.aborted) error = combatError(reason, 'Impossibile leggere il Compendium.');
      } finally {
        if (!controller.signal.aborted) loading = false;
      }
    }, 140);
    return () => { clearTimeout(timer); controller.abort(); };
  });

  async function pick(entry: CatalogItem) {
    if (picking) return;
    const request = pickRequests.begin();
    const reference = { entryId: entry.id, releaseId: entry.releaseId, revision: entry.revision };
    picking = true;
    error = '';
    try {
      const detail = await readEntry(campaignId, reference, language, request.signal);
      if (!request.current()) return;
      const stats = detail.data.statBlock as { hitPoints?: number; armorClass?: number;
        armorClassFormula?: { input: { kind: string } }; movement?: { mode: string; feet: number }[] } | undefined;
      const armorInput = stats?.armorClassFormula?.input.kind;
      onPick({
        reference, name: detail.name, kind: 'enemy', quantity: 1,
        maxHp: stats?.hitPoints, armorClass: stats?.armorClass,
        creatorBinding: armorInput === 'creatorAbility' || armorInput === 'creatorProficiency' ? false : undefined,
        speedFeet: stats?.movement?.find(rate => rate.mode === 'walk')?.feet,
        visibility: { ...defaultVisibility },
      });
    } catch (reason) {
      if (request.current()) error = combatError(reason, 'Impossibile leggere la creatura.');
    } finally {
      if (request.current()) picking = false;
    }
  }
</script>

<section class="creature-picker" aria-label="Creature del Compendium" aria-busy={loading || picking}>
  <div class="cb-fields">
    <label class="shell-field">Cerca nel Compendium
      <input type="search" placeholder="Nome della creatura" bind:value={query} oninput={() => offset = 0} />
    </label>
    <label class="shell-field">Tipo
      <select bind:value={kind} onchange={() => offset = 0}>
        <option value="creature">Creature</option>
        <option value="npc">PNG</option>
      </select>
    </label>
  </div>
  {#if error}<p class="shell-alert" role="alert">{error}</p>{/if}
  {#if loading}<p class="shell-hint" role="status">Ricerca in corso…</p>
  {:else if !entries.length}<p class="shell-hint">Nessuna voce trovata.</p>
  {:else}
    <ul class="cb-list">
      {#each entries as entry (`${entry.id}:${entry.releaseId}:${entry.revision}`)}
        <li>
          <button type="button" class="shell-button cb-pick" disabled={picking} onclick={() => pick(entry)}>
            <span><strong>{entry.name}</strong><small>{entry.sourceName}</small></span><Icon name="plus" size={18} />
          </button>
        </li>
      {/each}
    </ul>
    {#if offset || offset + entries.length < total}
      <div class="cb-actions">
        <button type="button" class="shell-button" disabled={!offset} onclick={() => offset = Math.max(0, offset - 25)}>Precedenti</button>
        <button type="button" class="shell-button" disabled={offset + entries.length >= total} onclick={() => offset += 25}>Successive</button>
      </div>
    {/if}
  {/if}
</section>

<style>
  .cb-pick { justify-content: space-between; text-align: start; width: 100%; }
  .cb-pick small { display: block; color: var(--muted); font-weight: normal; }
</style>
