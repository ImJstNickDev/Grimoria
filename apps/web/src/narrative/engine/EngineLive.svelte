<script lang="ts">
  import Icon from '../../ui/Icon.svelte';
  import EnginePlayer from './EnginePlayer.svelte';
  import { playerView, type Run } from './engine-api';
  let { campaignId, epoch, runs, currentPublication, onUpdate }: { campaignId: string; epoch: string; runs: Run[]; currentPublication?: string; onUpdate: () => void } = $props();
  let history = $state(false), selected = $state('');
  let fresh = $state<string[]>([]);
  const visible = $derived(runs.map((run) => ({ run, view: playerView(run) })));
  $effect(() => {
    const stamp = Date.now();
    const newest = visible.flatMap(({ view }) => view.reveals.filter((reveal) => reveal.revealedAtMs !== undefined && stamp - reveal.revealedAtMs < 8_000).map(({ activationId }) => activationId));
    if (newest.length) fresh = newest;
  });
  function currentReveal(reveal: { activationId: string; publicationId?: string }) {
    return fresh.includes(reveal.activationId) || (!!currentPublication && reveal.publicationId === currentPublication);
  }
  function usefulInteraction(view: ReturnType<typeof playerView>) {
    const request = view.interaction;
    return request && (request.type !== 'roll' || request.awaitingConfirmation) ? request : null;
  }
  const active = $derived(visible.filter(({ view }) => usefulInteraction(view) || view.reveals.some(currentReveal)));
  const archived = $derived(visible.filter(({ view }) => view.reveals.length || view.responses?.length));
  const opened = $derived(archived.find(({ run }) => run.id === selected));
</script>

{#each active as { run, view } (run.id)}
  <EnginePlayer {campaignId} {epoch} {run} view={{ ...view, interaction: usefulInteraction(view), responses: [], reveals: view.reveals.filter(currentReveal) }} {onUpdate} />
{/each}
{#if archived.length}
  <details class="n-tools ne-live-history" bind:open={history}>
    <summary>Storico delle esperienze <span>{archived.length}</span></summary>
    {#if history}
      <label>Esperienza<select aria-label="Esperienza nello storico" bind:value={selected}>
        <option value="">Scegli un’esperienza</option>
        {#each archived as { run } (run.id)}<option value={run.id}>{run.title}</option>{/each}
      </select></label>
      {#if opened}
        <div class="ne-live-history-detail"><span class="ne-player-kicker"><Icon name="book-open" size={17} />{opened.run.title}</span>
          {#key opened.run.id}<EnginePlayer {campaignId} {epoch} run={opened.run} view={{ ...opened.view, interaction: null }} {onUpdate} historical />{/key}
        </div>
      {/if}
    {/if}
  </details>
{/if}
