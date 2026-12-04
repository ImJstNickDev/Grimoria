import { api, ApiError } from '../../ui/api';
import { message, narrativePath } from '../api';
import type { Content } from '../model';
import type { Option, Graph } from './graph';

export type GraphIssue = { nodeId?: string; port?: string; field?: string; code?: string; message: string; severity?: string };
export type Status = 'running' | 'paused' | 'completed' | 'cancelled' | 'failed';
export type RunResult = { id: string; revision: number };
export type RunAction = {
  action: 'respond' | 'reveal' | 'close' | 'rollResult' | 'sequenceResult' | 'signal' | 'pause' | 'resume' | 'cancel' | 'retry' | 'revoke' | 'reclaim' | 'abstain' | 'decline' | 'correct' | 'continue' | 'cancelInteraction' | 'updateVariable';
  activationId?: string;
  participantId?: string;
  value?: unknown;
};
export type Interaction = {
  activationId: string;
  type: 'prompt' | 'reveal' | 'roll';
  title: string;
  description?: string;
  kind?: string;
  options?: Option[];
  response?: unknown;
  responseStatus?: 'answered' | 'abstained' | 'declined' | null;
  canRespond?: boolean;
  awaitingConfirmation?: boolean;
  allowAbstain?: boolean;
  allowDecline?: boolean;
  minSelections?: number | null;
  maxSelections?: number | null;
  resolutionReason?: string;
  editable?: boolean;
  deadlineAtMs?: number | null;
  mode?: string;
  visibility?: 'private' | 'aggregate' | 'individual';
  aggregate?: Record<string, number>;
  responses?: Record<string, unknown>;
  surface?: string;
  animation?: string;
  rollId?: string | null;
  durationMs?: number;
  dc?: number;
  modifier?: number;
  advantage?: string;
};
export type Reveal = { activationId: string; title: string; secret?: string; publicationId?: string; kind: string; surface: string; animation: string; durationMs?: number; revealedAtMs?: number };
export type PlayerState = {
  status: Status;
  interaction?: Interaction | null;
  reveals: Reveal[];
  responses?: { activationId: string; title: string; response: unknown; status?: string; options?: Option[]; correctedResponse?: unknown; aggregate?: Record<string, number>; responses?: Record<string, unknown> }[];
};
export type RunParticipant = {
  participantId: string;
  name?: string;
  accountId?: string;
  characterId?: string;
  view: PlayerState;
  variables?: Record<string, unknown>;
  correctableResponses?: { activationId: string; title: string; correctionKind: 'prompt' | 'roll'; kind?: string; options?: Option[]; response: unknown; correctedResponse?: unknown; rollId?: string }[];
};
export type RunPath = {
  id: number | string;
  nodeId: string;
  participants: string[];
  activationId?: string;
  waiting?: string | Record<string, unknown>;
  responses?: Record<string, unknown>;
  error?: string | null;
  errorCode?: string | null;
  title?: string;
  kind?: string;
  mode?: string;
  options?: Option[];
  event?: string;
  dc?: number;
  deadlineAtMs?: number;
  resolutionReason?: string;
  awaitingConfirmation?: boolean;
  total?: number;
  suggestedOutcome?: 'success' | 'failure';
  editableVariables?: { id: string; type: import('./graph').Variable['type']; value?: import('./graph').Variable['initial'] }[];
};
export type Run = RunResult & {
  title: string;
  status?: Status;
  simulation?: boolean;
  graph?: Graph;
  paths?: RunPath[];
  variables?: {group?: Record<string,unknown>};
  trace?: {partial:boolean; participants:Record<string,{completedNodes:string[]; traversedEdges:import('./graph').Edge[]}>};
  nextWakeAtMs?: number;
  view?: PlayerState;
  interaction?: Interaction | null;
  reveals?: Reveal[];
  responses?: PlayerState['responses'];
  participants?: RunParticipant[];
  recipients?: { participantId: string; name: string; revoked?: boolean }[];
  sourceRevision?: string;
  pauseReason?: string | null;
  error?: string | { code: string; message: string } | null;
  effects?: { activationId: string; kind: string; recipients: string[]; content?: Content; outputId?: string; operation?:string; allocations?:[string,import('../../game/inventory/api').Reward][] }[];
  previews?: (PlayerState & { participantId: string })[];
  history?: { kind?: string; type?: string }[];
};

export type RunPage = { items: Run[]; nextCursor?: string | null };

export function validateGraph(campaignId: string, graph: Graph) {
  return api<{ issues: GraphIssue[] }>(narrativePath(campaignId) + '/engine/validate', { method: 'POST', body: { graph } });
}

export const statusLabels: Record<Status, string> = {
  running: 'In corso', paused: 'In pausa', completed: 'Conclusa', cancelled: 'Interrotta', failed: 'Da verificare',
};

export function playerView(run: Run): PlayerState {
  return run.view ?? { status: run.status ?? 'running', interaction: run.interaction, reveals: run.reveals ?? [], responses: run.responses };
}

export function engineMessage(error: unknown) {
  return error instanceof ApiError && error.detail ? error.detail : message(error);
}
