<script lang="ts">
  import type { HitPointContext } from '../hp-model';
  import { newCommandId } from '../command';
  import { ApiError, errorMessage } from '../../ui/api';
  import { uncertainHitPointResult } from '../hp-api';
  import { spellReactionCommand, type SpellReaction } from './api';
  import { reactionTriggers } from './presentation';

  let {campaignId, characterId, reactions, context, onUpdate}: {
    campaignId: string; characterId: string; reactions: SpellReaction[]; context: HitPointContext; onUpdate: () => void;
  } = $props();
  let result = $state<Record<string, number | undefined>>({});
  let busy = $state(false);
  let error = $state('');

  async function apply(reaction: SpellReaction, kind: 'withdraw' | 'resolve') {
    if (busy) return;
    const total = result[reaction.id];
    if (kind === 'resolve' && (total == null || !Number.isInteger(total) || total < -100 || total > 200)) return;
    const id = newCommandId();
    const operation = kind === 'resolve' ? {kind, revision:reaction.revision, total:total!} as const :
      {kind, revision:reaction.revision} as const;
    const send = () => spellReactionCommand(campaignId, characterId, context, operation, id, reaction.id);
    busy = true;
    error = '';
    try {
      try { await send(); } catch (cause) {
        if (!uncertainHitPointResult(cause)) throw cause;
        await send();
      }
      onUpdate();
    } catch (cause) {
      error = cause instanceof ApiError && cause.detail ? cause.detail : errorMessage(cause, 'Reazione non aggiornata.');
    } finally {
      busy = false;
    }
  }
</script>

{#if reactions.length}
  <details class="reaction-review">
    <summary>Reazioni contestuali · {reactions.length}</summary>
    {#each reactions as reaction (reaction.id)}
      <section>
        <h3>{reaction.spells[0]?.name ?? 'Incantesimo'}</h3>
        <p>{reactionTriggers[reaction.trigger]} · {reaction.status === 'pending' ? 'Risposta attesa' : 'Da risolvere'}</p>
        {#if reaction.resolution?.roll}
          <label>{reaction.resolution.roll === 'targetConstitutionSave' ? 'Tiro salvezza su Costituzione' : 'Prova della caratteristica da incantatore'}
            {#if reaction.resolution.dc != null}<small>CD {reaction.resolution.dc}</small>{/if}
            <input type="number" step="1" min="-100" max="200" bind:value={result[reaction.id]} disabled={busy} />
          </label>
        {/if}
        <div class="response">
          <button type="button" class="shell-button" disabled={busy} onclick={() => apply(reaction, 'withdraw')}>Ritira</button>
          {#if reaction.resolution?.roll}
            <button type="button" class="shell-button shell-primary" disabled={busy || result[reaction.id] == null}
              onclick={() => apply(reaction, 'resolve')}>Registra risoluzione</button>
          {/if}
        </div>
      </section>
    {/each}
    {#if error}<p class="campaign-problem" role="alert">{error}</p>{/if}
  </details>
{/if}

<style>
  .reaction-review{border:1px solid var(--border);border-radius:var(--radius-control);padding:.38rem .72rem}
  summary{cursor:pointer;color:var(--accent);font-weight:620;min-height:var(--control-min);padding:.44rem 0}
  section{padding:.62rem 0;border-top:1px solid var(--border)}
  h3{font:1.1rem/1.25 var(--heading);margin:0 0 .22rem}
  p{margin:0 0 .45rem;color:var(--muted)}
  label{display:grid;max-width:22rem;gap:.2rem;margin:.5rem 0}
  .response{display:flex;gap:.45rem;flex-wrap:wrap}
</style>
