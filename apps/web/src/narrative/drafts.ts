import type { ReturnPoint } from './return-point';
import { getContext } from 'svelte';
import type { Content, NoticePolicy, Subtab, Target } from './model';
import type { RollKind, AttackCircumstances, AttackTarget, VehicleSelection, advantages } from './rolls';
import type { Graph } from './engine/graph';
import type { ToolOption } from './ToolReference.svelte';

export interface Drafts {
  tab?: Subtab;
  returnPoint?: ReturnPoint;
  chatText: Map<string, string>;
  totals: Map<string, { active: string; value?: number; helpId?: string; physicalDiceToken?: string }>;
  engineAnswers: Map<string, { value: unknown; signature: string }>;
  composer?: {
    content: Content;
    notice: NoticePolicy;
    targets: Target[];
    documentId?: string;
    version?: string;
    publishedVersion?: string;
    saved: string;
  };
  experience?: { mode?: 'blocks' | 'nodes'; layout?: import('./engine/studio/canvas-model').StudioLayout; title: string; graph: Graph; unsupported?: unknown; documentId?: string; revision?: string; publishedVersion?: string; saved: string };
  roll?: {
    targets: Target[];
    kind: RollKind;
    ability: string;
    skill: string;
    label: string;
    instructions: string;
    mode: keyof typeof advantages;
    dc?: number;
    publicDc: boolean;
    deadline: string;
    adjustment: number;
    helpCheck?: 'task' | 'tool';
    helpTask?: string;
    helpTool?: string;
    selectedTool?: ToolOption;
    vehicle?: VehicleSelection;
    attackTarget?: AttackTarget;
    attackCircumstances?: AttackCircumstances;
    notice: NoticePolicy;
    open: boolean;
  };
  archive?: {
    mediaOpen: boolean;
    q: string;
    kind: string;
    session: string;
    flag: string;
    selected: string;
    cursor: string;
    history: string[];
  };
}
function fresh(): Drafts {
  return { chatText: new Map(), totals: new Map(), engineAnswers: new Map() };
}
export const narrativeSessionKey = Symbol('narrative-session');
export function createNarrativeSession() {
  let scope = '',
    drafts = fresh();
  return {
    select(current: string) {
      if (current !== scope) {
        scope = current;
        drafts = fresh();
      }
      return drafts;
    },
    active: () => drafts,
    clear() {
      scope = '';
      drafts = fresh();
    },
  };
}
export function getNarrativeDrafts() {
  return (
    getContext<ReturnType<typeof createNarrativeSession> | undefined>(narrativeSessionKey)?.active() ?? fresh()
  );
}
