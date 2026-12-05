<script lang="ts">
  import { errorMessage } from '../../ui/api';
  import { uncertainHitPointResult } from '../hp-api';
  import { newCommandId } from '../command';
  import { readCastOptions, readMagicSheet, spellReactionCommand, type SpellReaction } from './api';
  import { reactionTriggers } from './presentation';

  let {campaignId, characterId, reactionId, revision, onDone}: {
    campaignId: string; characterId: string; reactionId: string; revision: number; onDone: () => void;
  } = $props();
  let reaction = $state<SpellReaction | undefined>();
  let active = $state(false);
  let saving = $state(false);
  let loading = $state(true);
  let error = $state('');
  const offered = $derived(reaction?.spells[0]);

  $effect(() => {
    const campaign = campaignId;
    const character = characterId;
    const id = reactionId;
    void revision;
    const ctl = new AbortController();
    loading = true;
    void readMagicSheet(campaign, character, ctl.signal).then(value => {
      if (!ctl.signal.aborted) {
        reaction = value.reactions?.find(item => item.id === id && item.status === 'pending');
        if (!reaction) active = false;
      }
    }).catch(cause => {
      if (!ctl.signal.aborted) error = errorMessage(cause, 'Opportunità di reazione non disponibile.');
    }).finally(() => { if (!ctl.signal.aborted) loading = false; });
    return () => ctl.abort();
  });

  async function decline() {
    const selected = reaction;
    if (!selected || !offered || saving) return;
    saving = true;
    error = '';
    try {
      const current = await readCastOptions(campaignId, characterId, offered.spell);
      const commandId = newCommandId();
      const send = () => spellReactionCommand(campaignId, characterId, current,
        {kind: 'decline', revision: selected.revision}, commandId, selected.id);
      try { await send(); } catch (cause) {
        if (!uncertainHitPointResult(cause)) throw cause;
        await send();
      }
      onDone();
    } catch (cause) {
      error = errorMessage(cause, 'Non è stato possibile comunicare la rinuncia.');
    } finally {
      saving = false;
    }
  }
</script>

{#if reaction && offered}
  <p class="trigger">{reactionTriggers[reaction.trigger]}</p>
  <h3>{offered.name}</h3>
  {#if active}
    {#await import('./CastWorkspace.svelte')}
      <p role="status">Apertura del lancio…</p>
    {:then {default:Workspace}}
      <Workspace {campaignId} {characterId} spell={offered.spell} {reactionId}
        runtime={null} onExit={() => { active = false; }} onCommitted={onDone} />
    {:catch}
      <p class="campaign-problem" role="alert">Il dialogo di lancio non è disponibile.</p>
    {/await}
  {:else}
    <p>Il Dungeon Master ha aperto una finestra di reazione per questo incantesimo.</p>
    <div class="response">
      <button type="button" class="shell-button" disabled={saving} onclick={decline}>Rinuncia</button>
      <button type="button" class="shell-button shell-primary" disabled={saving} onclick={() => { active = true; }}>Lancia</button>
    </div>
  {/if}
{:else if loading}
  <p role="status">Apertura dell’opportunità…</p>
{:else if !error}
  <p>L’opportunità di reazione è chiusa.</p>
{/if}
{#if error}<p class="campaign-problem" role="alert">{error}</p>{/if}

<style>
  .trigger{margin:0;color:var(--accent);font-weight:620;font-size:var(--label-size)}
  h3{margin:.12rem 0 .82rem;font:1.43rem/1.12 var(--heading)}
  .response{display:flex;flex-wrap:wrap;justify-content:end;gap:.45rem}
</style>
