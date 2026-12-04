import { campaignPath } from '../campaigns/api';
import { newCommandId } from '../game/command';
import type { Receipt } from './model';
import { api, ApiError, errorMessage } from '../ui/api';

export const narrativePath = (campaignId: string) => campaignPath(campaignId) + '/narrative';
export function read<T>(campaignId: string, path: string, signal?: AbortSignal) {
  return api<T>(narrativePath(campaignId) + path, { signal });
}
export function message(error: unknown) {
  if (error instanceof ApiError && error.status === 409)
    return 'La revisione è cambiata. Consulta i dati aggiornati e riprova.';
  if (error instanceof ApiError && error.status === 422)
    return 'Controlla i campi, i riferimenti e i destinatari selezionati.';
  if (error instanceof ApiError && error.status === 400)
    return error.detail || 'La richiesta contiene un valore non valido.';
  return errorMessage(error);
}
// A retry after a lost response must refer to the same explicit operation.
export function commandWriter() {
  let pending: { key: string; id: string; fields: Record<string, unknown> } | undefined;
  return async function write<T>(
    campaignId: string,
    path: string,
    method: string,
    epoch: string,
    fields: Record<string, unknown>,
  ) {
    const {
      expectedRevision: _revision,
      expectedProgramRevision: _programRevision,
      expectedPlaybackRevision: _playbackRevision,
      ...intent
    } = fields;
    const key = JSON.stringify([campaignId, path, method, epoch, intent]);
    if (pending?.key !== key) pending = { key, id: newCommandId(), fields: JSON.parse(JSON.stringify(fields)) };
    const attempt = pending;
    try {
      const result = await api<T>(narrativePath(campaignId) + path, {
        method,
        body: { protocolVersion: 1, commandId: attempt.id, expectedMembershipEpoch: epoch, ...attempt.fields },
      });
      if (pending === attempt) pending = undefined;
      return result;
    } catch (error) {
      if (pending === attempt && error instanceof ApiError && error.status >= 400 && error.status < 500)
        pending = undefined;
      throw error;
    }
  };
}

export function updateReceipt(
  campaignId: string,
  publicationId: string,
  changes: { state?: 'read' | 'delivered'; pinned?: boolean },
) {
  return api<Receipt>(narrativePath(campaignId) + '/inventory/' + encodeURIComponent(publicationId) + '/receipt', {
    method: 'PUT',
    body: changes,
  });
}
