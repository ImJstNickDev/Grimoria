import { campaignPath } from '../campaigns/api';
import { ApiError, api, errorMessage } from '../ui/api';
import { newCommandId } from './command';
import type { CastResultLink, HitPointContext, HitPointPreview, HitPointResult, HitPointValues, HitPointView, PreparedOperation } from './hp-model';

const hpPath = (campaignId: string, characterId: string) =>
  `${campaignPath(campaignId)}/characters/${encodeURIComponent(characterId)}/hp`;

export function readHitPoints(campaignId: string, characterId: string, signal: AbortSignal) {
  return api<HitPointView>(hpPath(campaignId, characterId), {signal});
}

export type Resurrection = {hitPoints: number; circumstance: string};

export function recordResurrection(campaignId: string, characterId: string, context: HitPointContext,
    result: Resurrection, commandId: string) {
  return api<{revision: number; hitPoints: HitPointValues}>(`${hpPath(campaignId, characterId)}/resurrection`, {
    method: 'POST', body: {protocolVersion: 1, commandId, ...result, expectedRevision: context.revision,
      expectedSessionId: context.sessionId, expectedMembershipEpoch: context.membershipEpoch},
  });
}

function commandBody({revision, sessionId, membershipEpoch, operation}: PreparedOperation) {
  return {expectedRevision: revision, expectedSessionId: sessionId, expectedMembershipEpoch: membershipEpoch, operation};
}

export function previewHitPoints(campaignId: string, characterId: string, prepared: PreparedOperation, signal: AbortSignal) {
  return api<HitPointPreview>(`${hpPath(campaignId, characterId)}/preview`, {
    method: 'POST', body: commandBody(prepared), signal,
  });
}

export function applyHitPoints(campaignId: string, characterId: string, prepared: PreparedOperation, signal?: AbortSignal,
    commandId = newCommandId(), castResult?: CastResultLink, creatureActionResultId?: string) {
  return api<HitPointResult>(hpPath(campaignId, characterId), {
    method: 'POST', body: {protocolVersion: 1, commandId, ...commandBody(prepared), castResult, creatureActionResultId}, signal,
  });
}

export const lostHitPointAccess = (error: unknown) => error instanceof ApiError &&
  ([401, 403, 404].includes(error.status) || error.code === 'membership_changed');

export const staleHitPoints = (error: unknown) => lostHitPointAccess(error) || (error instanceof ApiError &&
  ['revision_conflict', 'session_changed', 'command_id_reused', 'conflict'].includes(error.code));

export const uncertainHitPointResult = (error: unknown) => !(error instanceof ApiError) ||
  error.status >= 500 || error.code === 'invalid_response';

export function hitPointError(error: unknown, fallback: string) {
  if (error instanceof ApiError) {
    switch (error.code) {
      case 'revision_conflict': return 'I punti ferita sono cambiati. Verifica i valori aggiornati.';
      case 'membership_changed': return 'L’accesso alla campagna è cambiato. Controlla la scheda aggiornata.';
      case 'session_changed': return 'Lo stato della sessione è cambiato. Verifica le operazioni disponibili.';
      case 'manual_damage_required': return 'Il calcolo richiede una decisione al tavolo. Inserisci il danno finale.';
      case 'invalid_death_save': return 'Controlla il risultato naturale e il totale del tiro.';
      case 'confirmation_required': return 'Calcola una nuova anteprima e conferma il risultato.';
    }
    if (error.status === 422 || error.status === 400) return 'Controlla le quantità e i tipi di danno.';
  }
  return errorMessage(error, fallback);
}
