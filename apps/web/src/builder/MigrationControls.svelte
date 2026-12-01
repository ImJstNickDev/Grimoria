<script lang="ts">
  import { tick, untrack } from 'svelte';
  import { latestRequest } from '../campaigns/view';
  import { errorStatus } from '../campaigns/api';
  import { readLock } from '../catalog/api';
  import type { CatalogLock } from '../catalog/api';
  import type { EntryRef } from './api';
  import { dmError, migrateSheet, previewMigration } from './dm-api';
  import { migrationTargets, selectedMigrationRefs } from './migration';
  import type { MigrationPair, MigrationPreview } from './migration';
  import './dm-controls.css';

  let {campaignId, characterId, revision, references, isDm, onUpdate}: {
    campaignId: string;
    characterId: string;
    revision: number;
    references: readonly EntryRef[];
    isDm: boolean;
    onUpdate: () => void;
  } = $props();

  let expanded = $state(false);
  let lock = $state<CatalogLock | null>(null);
  let selectedPair = $state<ReturnType<typeof migrationTargets>[number] | null>(null);
  let preview = $state<MigrationPreview | null>(null);
  let selected = $state<number[]>([]);
  let reading = $state(false);
  let writing = $state(false);
  let problem = $state('');
  let notice = $state('');
  let panelButton = $state<HTMLButtonElement>();
  let previewHeading = $state<HTMLHeadingElement>();

  const requests = latestRequest();
  const targets = $derived(lock ? migrationTargets(references, lock) : []);
  const applicable = $derived(preview ? selectedMigrationRefs(preview.changes, selected) : []);
  const labels = {changed: 'Modificata', unchanged: 'Equivalente', replaced: 'Sostituita', retired: 'Ritirata'};

  $effect(() => {
    const id = campaignId;
    void characterId;
    void revision;
    if (isDm && expanded) untrack(() => void loadLock(id));
    return () => requests.cancel();
  });

  async function loadLock(id = campaignId) {
    const request = requests.begin();
    reading = true;
    problem = '';
    lock = null;
    selectedPair = null;
    preview = null;
    selected = [];
    try {
      const current = await readLock(id, request.signal);
      if (request.current()) lock = current;
    } catch (error) {
      if (request.current()) problem = dmError(error, 'Impossibile leggere i manuali attivi della campagna.');
    } finally {
      if (request.current()) reading = false;
    }
  }

  async function togglePanel() {
    expanded = !expanded;
    notice = '';
    await tick();
    if (!expanded) panelButton?.focus();
  }

  async function review(event: SubmitEvent) {
    event.preventDefault();
    if (!isDm || !selectedPair || reading || writing) return;
    const pair = {packId: selectedPair.packId, fromVersion: selectedPair.fromVersion, toVersion: selectedPair.toVersion};
    const request = requests.begin();
    reading = true;
    problem = '';
    notice = '';
    selected = [];
    preview = null;
    try {
      const result = await previewMigration(campaignId, characterId, pair, request.signal);
      if (!request.current()) return;
      if (result.sheetRevision !== revision) {
        problem = 'La scheda è stata aggiornata. Calcola di nuovo le differenze.';
        onUpdate();
        return;
      }
      preview = result;
      await tick();
      previewHeading?.focus();
    } catch (error) {
      if (request.current()) problem = dmError(error, 'Impossibile calcolare l’aggiornamento.');
    } finally {
      if (request.current()) reading = false;
    }
  }

  async function apply() {
    if (!isDm || !preview || preview.sheetRevision !== revision || !selectedPair || !applicable.length || reading || writing) return;
    const {packId, fromVersion, toVersion}: MigrationPair = selectedPair;
    writing = true;
    problem = '';
    try {
      await migrateSheet(campaignId, characterId, {packId, fromVersion, toVersion}, preview, applicable);
      notice = 'Le voci selezionate sono state aggiornate su questa scheda.';
      preview = null;
      selected = [];
      onUpdate();
      await tick();
      panelButton?.focus();
    } catch (error) {
      if (errorStatus(error) === 409) {
        preview = null;
        selected = [];
        selectedPair = null;
        onUpdate();
      }
      problem = dmError(error, 'Impossibile applicare l’aggiornamento.');
    } finally {
      writing = false;
    }
  }

  function changePair() {
    preview = null;
    selected = [];
    problem = '';
    notice = '';
  }
</script>

{#if isDm && references.length}
  <section class="campaign-panel dm-controls" aria-labelledby="character-migration-heading"
    data-pwa-update-blocked={writing || selected.length ? '' : undefined}>
    <div class="dm-controls-heading">
      <h3 id="character-migration-heading">Revisioni dei manuali</h3>
      <div class="campaign-actions">
        <button type="button" aria-expanded={expanded} bind:this={panelButton} disabled={writing} onclick={togglePanel}>
          {expanded ? 'Chiudi revisione' : 'Rivedi aggiornamenti'}
        </button>
      </div>
    </div>

    {#if expanded}
      {#if lock && targets.length}
        <form class="campaign-form dm-editor" onsubmit={review}>
          <label for="migration-pack-version">Manuale da aggiornare</label>
          <select id="migration-pack-version" bind:value={selectedPair} onchange={changePair} disabled={reading || writing}>
            <option value={null}>Scegli un aggiornamento</option>
            {#each targets as target (`${target.packId}/${target.fromVersion}/${target.toVersion}`)}
              <option value={target}>{target.name} · {target.fromVersion} → {target.toVersion}</option>
            {/each}
          </select>
          <button type="submit" disabled={!selectedPair || reading || writing}>Calcola le differenze</button>
        </form>
      {:else if lock}
        <p class="campaign-muted">I manuali fissati in campagna non offrono aggiornamenti per questa scheda.</p>
      {:else if !reading && problem}
        <div class="campaign-actions"><button type="button" onclick={() => loadLock()}>Riprova</button></div>
      {/if}
      {#if reading}<p class="campaign-muted" role="status">Verifica delle revisioni in corso…</p>{/if}
      {#if preview}
        <div class="campaign-inline">
          <h4 tabindex="-1" bind:this={previewHeading}>Impatto sulla scheda</h4>
          {#if preview.changes.length}
            <p class="campaign-muted">Seleziona le voci da portare alla nuova revisione.</p>
            <ul class="dm-review-list">
              {#each preview.changes as change, index (index)}
                <li>
                  {#if change.to && !change.reason}
                    <label class="dm-check">
                      <input type="checkbox" value={index} bind:group={selected} disabled={writing} />
                      <span>
                        <strong>{change.name}</strong> · {labels[change.status]}
                        <small>{change.from.packVersion}, rev. {change.from.revision} → {change.targetName ?? change.name}, {change.to.packVersion}, rev. {change.to.revision}</small>
                      </span>
                    </label>
                  {:else}
                    <strong>{change.name}</strong> · {labels[change.status]}
                    <small>{change.reason ?? 'La scheda conserva il riferimento alla revisione originale.'}</small>
                  {/if}
                  {#if change.dependencies?.length}
                    <details>
                      <summary>Riferimenti collegati</summary>
                      <ul>
                        {#each change.dependencies as dependency}
                          <li>
                            {#if dependency.from}{dependency.fromName ?? dependency.from.entryId} · {dependency.from.packVersion}, rev. {dependency.from.revision}{:else}Nuova voce{/if}
                            →
                            {#if dependency.to}{dependency.toName ?? dependency.to.entryId} · {dependency.to.packVersion}, rev. {dependency.to.revision}{:else}voce rimossa{/if}
                          </li>
                        {/each}
                      </ul>
                    </details>
                  {/if}
                </li>
              {/each}
            </ul>
            <div class="campaign-actions">
              <button type="button" class="campaign-primary" disabled={!applicable.length || reading || writing} onclick={apply}>
                Applica gli aggiornamenti selezionati ({applicable.length})
              </button>
            </div>
          {:else}
            <p class="campaign-muted">Questa revisione non modifica le scelte della scheda.</p>
          {/if}
        </div>
      {/if}
    {/if}
    {#if problem}<p class="campaign-problem" role="alert">{problem}</p>{/if}
    {#if notice}<p class="campaign-feedback" role="status">{notice}</p>{/if}
  </section>
{/if}
