<script lang="ts">
  import CompanionDialog from '../game/runtime/CompanionDialog.svelte';
  import { campaignDate } from '../campaigns/api';
  import { combatError, readEncounter, type CombatSceneContext } from './api';
  import CombatLog from './CombatLog.svelte';
  import type { Encounter, EncounterSummary } from './model';
  import type { Person } from '../campaigns/api';
  import HorizontalNavigation from '../ui/HorizontalNavigation.svelte';
  import CombatCommandStatus from './CombatCommandStatus.svelte';
  import CombatEncounter from './CombatEncounter.svelte';
  import CampaignCreatedObjects from './CampaignCreatedObjects.svelte';
  import CombatSceneBranches from './CombatSceneBranches.svelte';
  import CombatSummons from './CombatSummons.svelte';
  import EnvironmentalSuppression from './EnvironmentalSuppression.svelte';
  import EncounterLibrary from './EncounterLibrary.svelte';
  import type { CombatSession } from './session.svelte';
  import './combat.css';

  let { campaignId, session, people, compendiumAvailable, revision, combatRevision, rollsRevision,
    scene, onSceneClose }: {
    campaignId: string; session: CombatSession; people: Person[]; compendiumAvailable: boolean; revision: number;
    combatRevision: number; rollsRevision: number;
    scene?: CombatSceneContext; onSceneClose?: () => void;
  } = $props();

  let historical = $state.raw<Encounter>();
  let historicalTarget = $state<EncounterSummary>();
  let historyError = $state('');
  $effect(() => {
    const target = historicalTarget;
    if (!target) return;
    const controller = new AbortController();
    historical = undefined;
    historyError = '';
    void readEncounter(campaignId, target.id, controller.signal).then(result => {
      if (!controller.signal.aborted) historical = result;
    }).catch(error => {
      if (!controller.signal.aborted) historyError = combatError(error, 'Incontro non disponibile.');
    });
    return () => controller.abort();
  });
  let chosen = $state<'library' | 'active'>();
  const destinations = [{ id: 'library', label: 'Libreria' }, { id: 'active', label: 'Incontro attivo' }] as const;
  const tab = $derived(chosen ?? (session.view?.active ? 'active' : 'library'));
  const panelId = $props.id();
  let library = $state<ReturnType<typeof EncounterLibrary>>();

  function navigate(next: 'library' | 'active') {
    if (session.busy) return;
    if (tab === 'library' && next === 'active' && document.querySelector('.cb-library-editor')
      && !window.confirm('Vuoi scartare le modifiche a questo incontro?')) return;
    chosen = next;
  }
</script>

<section class="combat-dm" aria-label="Combattimento">
  <HorizontalNavigation label="Sezioni Combattimento" {destinations} current={tab} controls={panelId}
    placement="top" onNavigate={navigate} />
  <div class="cb-workspace-panel" id={panelId}>
    <CombatCommandStatus {session} onresolved={() => library?.resolvePending()} />
    {#if session.view?.mechanicsSuspended}
      <p class="shell-alert" role="status">Meccaniche sospese durante la verifica delle origini nel Compendium.</p>
    {/if}
    {#if session.view && !session.view.active && !session.view.mechanicsSuspended && compendiumAvailable}
      <CombatSummons {campaignId} {session} {combatRevision} catalogRevision={revision} />
    {/if}
    {#if session.view && !session.view.mechanicsSuspended && compendiumAvailable}
      {#key campaignId}<EnvironmentalSuppression {campaignId} {revision} onchanged={() => session.refresh(true)} />{/key}
    {/if}
    {#if session.view && !session.view.mechanicsSuspended}
      {#key campaignId}<CampaignCreatedObjects {campaignId} {combatRevision} {session} />{/key}
    {/if}
    {#if tab === 'library'}
      {#if !session.view?.mechanicsSuspended}
        <EncounterLibrary {campaignId} {people} {session} {compendiumAvailable} bind:this={library}
          onstart={() => chosen = 'active'} />
      {/if}
      {#if session.view?.concluded?.length}
        <details class="cb-historical">
          <summary>Ultimi incontri conclusi</summary>
          <ul class="cb-list">
            {#each session.view.concluded as entry (entry.id)}
              <li><button class="shell-button" type="button" onclick={() => historicalTarget = entry}>{entry.title}
                <small>{campaignDate.format(new Date(entry.endedAt))}</small>
              </button></li>
            {/each}
          </ul>
        </details>
      {/if}
    {:else if session.view?.active}
      {#if scene && onSceneClose && !session.view.mechanicsSuspended}
        {#if scene.encounterId === session.view.active.id}
          {#key `${scene.source.releaseId}:${scene.source.entryId}:${scene.source.revision}`}
            <CombatSceneBranches {campaignId} {scene} encounter={session.view.active} {session}
              catalogRevision={revision} onclose={onSceneClose} />
          {/key}
        {:else}
          <p class="shell-hint" role="status">La scena appartiene a un altro incontro.</p>
          <button class="shell-button shell-plain" type="button" onclick={onSceneClose}>Chiudi i rami</button>
        {/if}
      {/if}
      {#key session.view.active.id}
        <CombatEncounter {campaignId} encounter={session.view.active} {session} {people} {compendiumAvailable} {revision} {combatRevision} {rollsRevision} />
      {/key}
    {:else if !session.view?.mechanicsSuspended}
      <div class="cb-empty">
        <p>{session.view ? 'Nessun incontro in corso.' : 'Caricamento dell’incontro…'}</p>
        <button type="button" class="shell-button shell-plain" onclick={() => chosen = 'library'}>Apri la libreria</button>
      </div>
    {/if}
  </div>
</section>


{#if historicalTarget}
  <CompanionDialog title={historicalTarget.title} onclose={() => historicalTarget = undefined}>
    <p class="cb-dialog-context">Incontro concluso · Round {historical?.round ?? historicalTarget.round}</p>
    {#if historyError}<p class="shell-alert" role="alert">{historyError}</p>
    {:else if historical}
      <section aria-label="Ordine di iniziativa finale">
        <h3>Iniziativa finale</h3>
        <ol class="cb-list">
          {#each historical.rows as row (row.id)}<li class="cb-history-row">{row.total ?? '—'} · {row.name}</li>{/each}
        </ol>
      </section>
      <section aria-label="Registro dell’incontro">
        <h3>Registro</h3>
        <CombatLog {campaignId} encounter={historical} />
      </section>
    {:else}<p class="shell-hint" role="status">Caricamento del registro…</p>{/if}
  </CompanionDialog>
{/if}

<style>
  .cb-historical { margin-block: 1.1rem; padding-block-start: .65rem; border-block-start: 1px solid var(--border); }
  .cb-historical button { display: flex; justify-content: space-between; width: 100%; text-align: start; }
  .cb-historical button small { color: var(--muted); font-weight: normal; }
  .cb-history-row { padding-block: .4rem; overflow-wrap: anywhere; }
</style>
