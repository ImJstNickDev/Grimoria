<script lang="ts">
  import { untrack } from 'svelte';
  import { latestRequest } from '../campaigns/view';
  import { newCommandId } from '../game/command';
  import { combatError, uncertainCombatResult } from './api';
  import CombatCreatedObjects from './CombatCreatedObjects.svelte';
  import { readCreatedObjects, updateCreatedObject, type CampaignCreatedObjects, type CreatedObjectCommand } from './created-objects';
  import type { CombatSession } from './session.svelte';

  let { campaignId, combatRevision, session }: {campaignId: string; combatRevision: number; session: CombatSession} = $props();
  const requests = latestRequest();
  let view = $state.raw<CampaignCreatedObjects>();
  let loadedCampaign = $state<string>();
  let pending = $state.raw<CreatedObjectCommand>();
  let busy = $state(false);
  let error = $state('');
  const current = $derived(loadedCampaign === campaignId ? view : undefined);

  async function refresh(id: string) {
    const request = requests.begin();
    try {
      const value = await readCreatedObjects(id, request.signal);
      if (request.current()) {
        loadedCampaign = id;
        view = value;
        if (!busy && !pending) error = '';
      }
    } catch (reason) {
      if (request.current()) {
        view = undefined;
        error = combatError(reason, 'Registro degli oggetti creati non disponibile.');
      }
    }
  }

  $effect(() => {
    const id = campaignId;
    void combatRevision;
    void session.view?.sessionId;
    untrack(() => void refresh(id));
    return () => requests.cancel();
  });

  async function send(command: CreatedObjectCommand) {
    if (busy) return false;
    const id = campaignId;
    busy = true;
    error = '';
    try {
      await updateCreatedObject(id, command);
      pending = undefined;
      await Promise.all([refresh(id), session.refresh(true)]);
      return true;
    } catch (reason) {
      pending = uncertainCombatResult(reason) ? command : undefined;
      error = pending ? 'L’esito va verificato. Puoi inviare di nuovo lo stesso comando.'
        : combatError(reason, 'Operazione sull’oggetto non riuscita.');
      if (!pending) await refresh(id);
      return false;
    } finally {
      busy = false;
    }
  }

  function submit(operation: object, revision?: number) {
    if (!current?.sessionId || pending) return Promise.resolve(false);
    return send({
      protocolVersion:1, commandId:newCommandId(), expectedSessionId:current.sessionId,
      expectedMembershipEpoch:current.membershipEpoch, expectedObjectRevision:revision, operation,
    });
  }
</script>

<CombatCreatedObjects {session} encounter={session.view?.active ?? undefined}
  campaign={{view:current,error,busy,uncertain:Boolean(pending),submit,retry:() => pending ? send(pending) : Promise.resolve(false)}} />
{#if !current && error}<p class="shell-alert" role="alert">{error}</p>{/if}
