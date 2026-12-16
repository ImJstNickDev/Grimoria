import { latestRequest } from '../campaigns/view';
import { newCommandId } from '../game/command';
import { combatError, postCombat, previewCombatSaves, previewCreatureAttackMode, readCombat, uncertainCombatResult, type Command, type SavePreviewSource } from './api';
import type { CombatView, CreatureAttackCircumstances, FightCommand } from './model';

export function createCombatSession(campaign: () => string) {
  const requests = latestRequest();
  let view = $state.raw<CombatView>();
  let error = $state('');
  let busy = $state(false);
  let uncertain = $state.raw<Command>();
  let scope: string | undefined;
  let generation = 0;
  let pendingRead: Promise<void> | undefined;
  let pendingLibrary = false;

  function restrict(next?: string) {
    if (scope === next) return;
    requests.cancel();
    pendingRead = undefined;
    pendingLibrary = false;
    scope = next;
    generation++;
    view = undefined;
    error = '';
    uncertain = undefined;
    busy = false;
  }

  async function load(activeOnly: boolean) {
    if (!scope) return;
    const request = requests.begin();
    const hadView = view !== undefined;
    try {
      const current = await readCombat(campaign(), request.signal, activeOnly && hadView);
      if (request.current()) {
        const keep = activeOnly && hadView && current.membershipEpoch === view?.membershipEpoch;
        view = keep ? { definitions: view?.definitions, concluded: view?.concluded, ...current } : current;
      }
    } catch (reason) {
      if (!request.current()) return;
      view = undefined;
      error = combatError(reason, 'Impossibile aggiornare il combattimento.');
    }
  }

  function refresh(activeOnly = false) {
    pendingLibrary ||= !activeOnly || !view;
    const reading = load(!pendingLibrary);
    pendingRead = reading;
    void reading.then(() => {
      if (pendingRead === reading) {
        pendingRead = undefined;
        pendingLibrary = false;
      }
    });
    return reading;
  }

  async function readAfterWrite(activeOnly: boolean) {
    await refresh(activeOnly);
    // Realtime can supersede the response read for the same commit.
    // Wait for that read as well before exposing a new command.
    while (pendingRead) await pendingRead;
  }

  async function post(command: Command) {
    if (busy) return false;
    const requestGeneration = generation;
    busy = true;
    error = '';
    try {
      await postCombat(campaign(), command);
      if (requestGeneration !== generation) return false;
      uncertain = undefined;
      await readAfterWrite(!['saveDefinition', 'duplicateDefinition', 'conclude'].includes(command.kind));
      return requestGeneration === generation;
    } catch (reason) {
      if (requestGeneration !== generation) return false;
      uncertain = uncertainCombatResult(reason) ? command : undefined;
      error = uncertain
        ? 'L’esito dell’operazione è da verificare. Puoi inviare di nuovo lo stesso comando.'
        : combatError(reason, 'Impossibile completare l’operazione.');
      await readAfterWrite(false);
      return false;
    } finally {
      if (requestGeneration === generation) busy = false;
    }
  }

  const command: FightCommand = (kind, payload = {}, revision, encounterId) => {
    if (!view || uncertain || !scope) return Promise.resolve(false);
    return post({
      protocolVersion: 1,
      commandId: newCommandId(),
      expectedMembershipEpoch: view.membershipEpoch,
      expectedSessionId: view.sessionId,
      expectedRevision: kind === 'endParkedSummon' ? 0 : revision ?? view.active?.revision ?? 0,
      encounterId: kind === 'endParkedSummon' ? undefined : encounterId ?? view.active?.id,
      kind, payload,
    });
  };

  return {
    previewAttackMode(encounterId: string, participantId: string, targetId: string, circumstances: CreatureAttackCircumstances,
        independentAttack: boolean, revision: number, signal: AbortSignal) {
      if (!view) return Promise.reject(new Error('Incontro non disponibile.'));
      return previewCreatureAttackMode(campaign(), encounterId, participantId, targetId, circumstances, independentAttack,
        {revision, membershipEpoch: view.membershipEpoch, sessionId: view.sessionId}, signal);
    },
    previewSaves(encounterId: string, participantId: string, source: SavePreviewSource, targetIds: string[],
      revision: number, signal: AbortSignal) {
      return previewCombatSaves(campaign(), encounterId, participantId, source, targetIds, revision, signal);
    },
    get view() { return view; },
    get error() { return error; },
    get busy() { return busy; },
    get uncertain() { return Boolean(uncertain); },
    restrict, refresh, command,
    retry() { return uncertain ? post(uncertain) : refresh(); },
  };
}

export type CombatSession = ReturnType<typeof createCombatSession>;
