<script lang="ts">
  import { onMount } from 'svelte';
  import CombatEncounter from '../../../src/combat/CombatEncounter.svelte';
  import CombatPlayer from '../../../src/combat/CombatPlayer.svelte';
  import CombatWorkspace from '../../../src/combat/CombatWorkspace.svelte';
  import CampaignCatalog from '../../../src/catalog/CampaignCatalog.svelte';
  import Rolls from '../../../src/narrative/Rolls.svelte';
  import type { CombatSceneContext } from '../../../src/combat/api';
  import { createCombatSession } from '../../../src/combat/session.svelte';
  import '../../../src/combat/combat.css';

  const campaignId = 'synthetic-combat';
  const query = new URLSearchParams(location.search);
  const dm = query.get('role') === 'dm';
  const sceneMode = query.get('scene') === '1';
  const gripMode = query.get('grip') === '1';
  const objectsMode = query.get('objects') === '1';
  const session = createCombatSession(() => campaignId);
  const encounter = $derived(session.view?.active);
  let scene = $state.raw<CombatSceneContext>();
  let revision = $state(0);

  onMount(() => {
    session.restrict(campaignId);
    void session.refresh();
    const refresh = () => void session.refresh(true);
    const catalogChanged = () => revision++;
    window.addEventListener('fixture:combat-changed', refresh);
    window.addEventListener('fixture:catalog-changed', catalogChanged);
    return () => {
      window.removeEventListener('fixture:combat-changed', refresh);
      window.removeEventListener('fixture:catalog-changed', catalogChanged);
    };
  });
</script>

{#if sceneMode}
  {#if scene && dm}
    <CombatWorkspace {campaignId} {session} {scene} onSceneClose={() => scene = undefined} people={[]}
      compendiumAvailable={false} {revision} combatRevision={0} rollsRevision={0} />
  {:else}
    <CampaignCatalog {campaignId} canManage={dm} onOpenCombatScene={dm ? next => scene = next : undefined} />
  {/if}
{:else if dm && objectsMode}
  <CombatWorkspace {campaignId} {session} onSceneClose={() => {}} people={[]}
    compendiumAvailable={false} {revision} combatRevision={0} rollsRevision={0} />
{:else if dm}
  {#if encounter}
    <CombatEncounter {campaignId} {encounter} {session} people={[]} compendiumAvailable={false}
      revision={encounter.revision ?? 0} combatRevision={encounter.revision ?? 0} rollsRevision={0} />
  {/if}
  {#if gripMode && session.view}
    <Rolls {campaignId} epoch={session.view.membershipEpoch} isDm={dm} {revision} onUpdate={() => {}}
      people={[{name:'Lina Cartografa',accountId:'fixture-rider',characterId:'10000000-0000-4000-8000-000000000013'}]} />
  {/if}
{:else}
  <CombatPlayer {campaignId} {session} suppressed={false} revision={encounter?.revision ?? 0} />
{/if}
