<script lang="ts">
  import { onMount } from 'svelte';
  import CombatEncounter from '../../../src/combat/CombatEncounter.svelte';
  import CombatPlayer from '../../../src/combat/CombatPlayer.svelte';
  import { createCombatSession } from '../../../src/combat/session.svelte';
  import '../../../src/combat/combat.css';

  const campaignId = 'synthetic-combat';
  const dm = new URLSearchParams(location.search).get('role') === 'dm';
  const session = createCombatSession(() => campaignId);
  const encounter = $derived(session.view?.active);

  onMount(() => {
    session.restrict(campaignId);
    void session.refresh();
    const refresh = () => void session.refresh(true);
    window.addEventListener('fixture:combat-changed', refresh);
    return () => window.removeEventListener('fixture:combat-changed', refresh);
  });
</script>

{#if dm}
  {#if encounter}
    <CombatEncounter {campaignId} {encounter} {session} people={[]} compendiumAvailable={false}
      revision={encounter.revision ?? 0} combatRevision={encounter.revision ?? 0} rollsRevision={0} />
  {/if}
{:else}
  <CombatPlayer {campaignId} {session} suppressed={false} revision={encounter?.revision ?? 0} />
{/if}
