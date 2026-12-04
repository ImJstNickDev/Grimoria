<script lang="ts">
  import { onDestroy } from 'svelte';
  import { builderError } from '../../builder/api';
  import { ApiError } from '../../ui/api';
  import { newCommandId } from '../command';
  import { readInventory, submit, type Intent, type Inventory } from './api';
  import Icon from '../../ui/Icon.svelte';
  let {
    campaignId,
    characterId,
    offerId,
    revision,
    onDone,
  }: { campaignId: string; characterId: string; offerId: string; revision: number; onDone: () => void } =
    $props();
  let view = $state.raw<Inventory | null>(null),
    error = $state(''),
    busy = $state(false),
    retry = $state.raw<Intent | null>(null),
    refresh = $state(0);
  const offer = $derived(
    view?.offers.find((o) => o.id === offerId && o.direction === 'incoming' && o.status === 'pending'),
  );
  const commits = new AbortController();
  onDestroy(() => commits.abort());
  $effect(() => {
    void revision;
    void refresh;
    const ctl = new AbortController();
    readInventory(campaignId, characterId, ctl.signal)
      .then((data) => {
        if (!ctl.signal.aborted) view = data;
      })
      .catch((e) => {
        if (!ctl.signal.aborted) {
          view = null;
          error = builderError(e, 'Offerta non disponibile.');
        }
      });
    return () => ctl.abort();
  });
  async function answer(kind: string) {
    if (!view || !offer || busy) return;
    const cmd =
      retry ??
      ({
        protocolVersion: 1,
        commandId: newCommandId(),
        expectedRevision: view.revision,
        expectedMembershipEpoch: view.membershipEpoch,
        expectedSessionId: view.sessionId,
        operation: { kind, offerId, expectedOfferRevision: offer.revision },
      } satisfies Intent);
    busy = true;
    error = '';
    try {
      await submit(campaignId, characterId, cmd, false, commits.signal);
      if (!commits.signal.aborted) onDone();
    } catch (e) {
      if (!commits.signal.aborted) {
        retry = e instanceof ApiError && e.status < 500 && e.code !== 'invalid_response' ? null : cmd;
        error = builderError(e, 'La risposta non è arrivata. Riprova lo stesso comando.');
        refresh++;
      }
    } finally {
      if (!commits.signal.aborted) busy = false;
    }
  }
</script>

{#if offer}<div class="inv-fields" aria-busy={busy}>
    <p>{offer.counterpartyName} vuole consegnarti un oggetto.</p>
    <div class="inv-fact">
      <span><Icon name="equipment" size={20} /> {offer.item.name}</span><strong>× {offer.quantity}</strong>
    </div>
    {#if offer.reason}<p>{offer.reason}</p>{/if}
    {#if offer.available === false}<p>La quantità offerta non è più disponibile.</p>{/if}
    <div class="inv-actions">
      <button
        type="button"
        class="shell-button"
        disabled={busy || (!!retry && retry.operation.kind !== 'declineOffer')}
        onclick={() => answer('declineOffer')}>Rifiuta</button
      ><button
        type="button"
        class="shell-button shell-primary"
        disabled={busy || offer.available === false || (!!retry && retry.operation.kind !== 'acceptOffer')}
        onclick={() => answer('acceptOffer')}>Accetta</button
      >
    </div>
  </div>{:else if view}<p>L’offerta non è più in attesa.</p>{:else if !error}<p role="status">
    Apertura dell’offerta…
  </p>{/if}
{#if error}<p role="alert" class="campaign-problem">{error}</p>{/if}
