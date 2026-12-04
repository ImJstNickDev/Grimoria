import { campaignPath } from '../../campaigns/api';
import { api, ApiError, errorMessage } from '../../ui/api';
import { uncertainHitPointResult } from '../hp-api';
import { newCommandId } from '../command';
import type { CharacterRests, Roster, Resolution, RestKind, Selection } from './model';

const root = (campaign: string) => campaignPath(campaign) + '/rests';
const characterPath = (campaign: string, character: string) =>
  campaignPath(campaign) + '/characters/' + encodeURIComponent(character) + '/rests';

export const readRoster = (campaign: string, signal: AbortSignal) => api<Roster>(root(campaign), {signal});
export const readRests = (campaign: string, character: string, signal: AbortSignal) =>
  api<CharacterRests>(characterPath(campaign, character), {signal});

export function restError(error: unknown) {
  if (error instanceof ApiError && error.status === 409) return 'La situazione è cambiata. Verifica i dati aggiornati.';
  return errorMessage(error, 'Impossibile completare l’operazione. Riprova.');
}

// Keep the same id when the transport loses the receipt for an unchanged command.
export function restWriter() {
  let previous: {signature: string; body: object} | undefined;
  async function send<T>(path: string, context: {sessionId:string|null; membershipEpoch:string}, intent: object, fields: object) {
    const signature = JSON.stringify([path, context.sessionId, context.membershipEpoch, intent]);
    if (previous?.signature !== signature) previous = {signature, body:{
      protocolVersion:1, commandId:newCommandId(), expectedSessionId:context.sessionId,
      expectedMembershipEpoch:context.membershipEpoch, ...fields,
    }};
    try {
      const result = await api<T>(path, {method:'POST', body:previous.body});
      previous = undefined;
      return result;
    } catch (error) {
      if (!uncertainHitPointResult(error)) previous = undefined;
      throw error;
    }
  }
  return {
    declare(campaign: string, roster: Roster, kind: RestKind, participants: Selection[], requirementsConfirmed: boolean) {
      return send<{restId:string; participants:{characterId:string; revision:number; pendingChoices:number}[]}>(
        root(campaign), roster, {kind, requirementsConfirmed, participants:participants.map(({characterId, overrideReason}) => ({characterId, overrideReason}))},
        {kind, participants, requirementsConfirmed});
    },
    resolve(campaign: string, character: string, view: CharacterRests, restId: string, choiceId: string, resolution: Resolution) {
      return send(characterPath(campaign, character) + '/' + encodeURIComponent(restId) + '/choices',
        view, {choiceId, resolution}, {expectedRevision:view.revision, choiceId, resolution});
    },
  };
}
