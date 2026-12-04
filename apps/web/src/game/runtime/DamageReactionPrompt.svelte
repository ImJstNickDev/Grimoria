<script lang="ts">
  import { untrack } from 'svelte';
  import { errorMessage } from '../../ui/api';
  import { uncertainHitPointResult } from '../hp-api';
  import { hpInteger } from '../hp-model';
  import { newCommandId } from '../command';
  import { listDamageReactions, resolveDamageReaction, type PendingReaction, type ReactionAction, type ReactionTarget } from '../damage-reactions';
  import CompanionDialog from './CompanionDialog.svelte';

  let { target, revision, membershipEpoch, canCancel, onchange, embedded = false, reactionId }: {
    target: ReactionTarget;
    revision?: number;
    membershipEpoch: string;
    canCancel: boolean;
    onchange?: () => void;
    embedded?: boolean;
    reactionId?: string;
  } = $props();

  let pending = $state.raw<PendingReaction | null>(null);
  let open = $state(false);
  let physicalRoll = $state<number>();
  let saving = $state(false);
  let error = $state('');
  let outcome = $state('');

  $effect(() => {
    const scope = target;
    const requested = reactionId;
    void revision;
    void membershipEpoch;
    const controller = new AbortController();
    let timeout: ReturnType<typeof setTimeout> | undefined;
    void listDamageReactions(scope, controller.signal).then(result => {
      if (controller.signal.aborted) return;
      const next = requested && result.pending?.id !== requested ? null : result.pending;
      if (next?.id !== untrack(() => pending?.id)) {
        physicalRoll = undefined;
        open = false;
        error = '';
      }
      pending = next;
      if (next) {
        const expiresIn = Math.max(0, Date.parse(next.expiresAt) - Date.now());
        timeout = setTimeout(() => { pending = null; open = false; }, expiresIn);
      }
    }).catch(() => {
      if (!controller.signal.aborted) {
        pending = null;
        open = false;
      }
    });
    return () => { controller.abort(); clearTimeout(timeout); };
  });

  async function answer(action: ReactionAction) {
    if (!pending || saving) return;
    const request = pending;
    const scope = target;
    const epoch = membershipEpoch;
    const roll = action === 'accept' ? physicalRoll : undefined;
    const commandId = newCommandId();
    saving = true;
    error = '';
    outcome = '';
    const send = () => resolveDamageReaction(scope, request, epoch, action, roll, commandId);
    try {
      let receipt;
      try {
        receipt = await send();
      } catch (problem) {
        if (!uncertainHitPointResult(problem)) throw problem;
        receipt = await send();
      }
      open = false;
      pending = null;
      outcome = receipt.reaction?.followUp === 'redirect' ? 'Danno annullato. Verifica al tavolo se puoi redirigere l’attacco.'
        : receipt.reaction?.followUp === 'catch' ? 'Danno annullato. Verifica al tavolo se puoi afferrare il proiettile.'
        : receipt.status === 'cancelled' ? 'Richiesta annullata.' : 'Danno registrato.';
      onchange?.();
    } catch (problem) {
      error = errorMessage(problem, 'Impossibile risolvere la reazione.');
    } finally {
      saving = false;
    }
  }
</script>

{#snippet controls(request: PendingReaction)}
  <p>Il Dungeon Master ha registrato un attacco. Puoi usare la reazione prima di applicare il danno.</p>
  {#if request.physicalDieSides}
    <label class="result">Risultato del d{request.physicalDieSides}
      <input type="number" min="1" max={request.physicalDieSides} inputmode="numeric" bind:value={physicalRoll} disabled={saving} />
    </label>
  {/if}
  {#if error}<p class="problem" role="alert">{error}</p>{/if}
  <div class="actions">
    {#if canCancel}<button type="button" class="shell-button shell-plain" disabled={saving} onclick={() => answer('cancel')}>Annulla richiesta</button>{/if}
    <button type="button" class="shell-button" disabled={saving} onclick={() => answer('decline')}>Rinuncia alla reazione</button>
    <button type="button" class="shell-button shell-primary" onclick={() => answer('accept')}
      disabled={saving || (!!request.physicalDieSides && (!hpInteger(physicalRoll, 1) || physicalRoll > request.physicalDieSides))}>Usa reazione</button>
  </div>
{/snippet}

{#if pending}
  {#if embedded}
    <h3>{pending.title}</h3>
    {@render controls(pending)}
  {:else}
    <button type="button" class="shell-button" onclick={() => { open = true; outcome = ''; }}>Reazione in attesa · {pending.title}</button>
    {#if open}
      <CompanionDialog title={pending.title} busy={saving} onclose={() => { open = false; }}>
        {@render controls(pending)}
      </CompanionDialog>
    {/if}
  {/if}
{/if}
{#if outcome}<p role="status">{outcome}</p>{/if}

<style>
  .result { display: grid; width: min(100%, 12rem); gap: var(--space-2); margin-block: var(--space-4); }
  .actions { display: flex; flex-wrap: wrap; justify-content: flex-end; gap: var(--space-2); }
  .problem { color: var(--error); }
</style>
