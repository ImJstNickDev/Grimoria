import { campaignPath } from '../campaigns/api';
import type { Character } from '../campaigns/api';
import { api, ApiError, errorMessage } from '../ui/api';
import type { Transcription } from './transcription';

export type EntryRef = {packId: string; packVersion: string; entryId: string; revision: number};
export type SheetReference = EntryRef & {releaseId: string; name?: string; sourceName?: string; kind?: string};
export type CatalogOption = {reference: EntryRef; name: string; kind: string; source: string; sourceName: string; edition: string};
export type BuilderOptions = CatalogOption[];
export type Ability = 'str' | 'dex' | 'con' | 'int' | 'wis' | 'cha';
export type AbilityMethod = 'point-buy' | 'physical-rolls' | 'standard-array';
export type AbilityAssignment = {method: AbilityMethod; scores: Record<Ability, number>};
export type ChoiceReplacement = {choiceId: string; oldOption: string; newOption: string};
export type BuildInput = {
  species?: EntryRef | null;
  background?: EntryRef | null;
  classes: EntryRef[];
  abilities?: AbilityAssignment | null;
  choices: Record<string, string[]>;
  equipped?: EntryRef[];
  hpRolls?: Record<number, number>;
  replacements?: Record<string, ChoiceReplacement>;
};
export type Diagnostic = {code: string; path: string; message: string};
export type ChoiceOption = {id: string; entry?: EntryRef | null; name: string; available: boolean; issues: Diagnostic[]};
export type ChoiceView = {
  id: string; label: string; level: number; source: EntryRef; min: number; max: number; options: ChoiceOption[];
};
export type ReplacementView = {
  id: string; level: number; source: EntryRef; kind: 'feat' | 'spell'; options: ChoiceOption[]; candidates: ChoiceView[];
};
export type AppliedReplacement = {id: string; level: number; source: EntryRef; removed: EntryRef; acquired: EntryRef};
export type DerivedContribution = {source: EntryRef | null; level: number | null; operation: string; amount: number; description: string; applied: boolean};
export type DerivedValue = {
  base: number; value: number; unit?: string | null; contributions: DerivedContribution[]; overrideValue?: number | null;
};
export type DerivedResource = {
  key: string; entry?: EntryRef | null; maximum: number; recovery?: string | null; unit?: string | null;
  spellLevel?: number | null; sources: EntryRef[];
};
export type DerivedProficiency = {key: string; entry?: EntryRef | null; sources: EntryRef[]};
export type DerivedStatistics = {
  values: Record<string, DerivedValue>; proficiencies: DerivedProficiency[]; resources: DerivedResource[]; diagnostics: Diagnostic[];
};
export type Benefit = {
  kind: 'entry' | 'proficiency' | 'modifier' | 'resource' | 'rule'; entry?: EntryRef | null; quantity?: number;
  amount?: number; description?: string;
};
export type Grant = {source: EntryRef; level: number; benefit: Benefit; alsoGrantedBy?: {source: EntryRef; level: number}[]};
export type ArmorMode = 'manual' | 'assisted' | 'automatic';
export type DraftPolicy = {armorClass?: number | null; acceptArmorClassSuggestion?: boolean};
export type ArmorClassPolicy = {mode: ArmorMode; rule: string; suggestedValue: number | null; appliedValue: number | null; corrected: boolean};
export type Evaluation = {
  complete: boolean;
  references?: EntryRef[];
  choices: ChoiceView[];
  retainedChoices: Record<string, string[]>;
  replacements?: ReplacementView[];
  appliedReplacements?: AppliedReplacement[];
  issues: Diagnostic[];
  levels: {level: number; class: EntryRef; classLevel: number}[];
  classLevels: {class: EntryRef; level: number}[];
  grants: Grant[];
  abilities?: (AbilityAssignment & {pointBuy?: {costs: Record<Ability, number>; spent: number; budget: number; remaining: number} | null}) | null;
  stats?: DerivedStatistics | null;
  armorClassPolicy?: ArmorClassPolicy;
};
export type DraftMode = 'guided' | 'transcription';
export type Draft = {
  id: string; accountId: string; mode: DraftMode; revision: number; name: string; build: BuildInput;
  targetLevel: number; transcription?: Transcription | null; evaluation?: Evaluation | null; policy?: DraftPolicy;
  legacyCharacterId?: string | null; characterId: string | null; updatedAt: string;
};
export type DraftChanges = Pick<Draft, 'revision' | 'name' | 'build' | 'targetLevel' | 'transcription' | 'policy'>;
export type DraftSummary = Pick<Draft, 'id' | 'name' | 'mode' | 'characterId' | 'legacyCharacterId' | 'updatedAt' | 'accountId'>;
export type SheetLifecycle = {
  deathState: 'alive' | 'pending' | 'finalized';
  advancement: {id: string; fromLevel: number; toLevel: number} | null;
};
export type SheetState = Partial<Transcription>;
export type Sheet = {
  id: string; accountId: string; name: string; status: Character['status']; mode: DraftMode;
  revision: number; build: BuildInput; state: SheetState; evaluation?: Evaluation | null; references: SheetReference[];
  history: {revision: number; actorId: string; action: string; details: Record<string, unknown>; createdAt: string}[];
  lifecycle?: SheetLifecycle;
};
export type CatalogPage = {entries: CatalogOption[]; nextOffset: number | null; configured: boolean};
type CatalogFilters = {kind?: string; query?: string; limit?: number; offset?: number};
const builderPath = (campaignId: string) => `${campaignPath(campaignId)}/builder`;
const draftsPath = (campaignId: string) => `${builderPath(campaignId)}/drafts`;
const draftPath = (campaignId: string, draftId: string) => `${draftsPath(campaignId)}/${encodeURIComponent(draftId)}`;

export function readBuilderCatalog(campaignId: string, filters: CatalogFilters = {}, signal?: AbortSignal) {
  const query = new URLSearchParams();
  if (filters.kind) query.set('kind', filters.kind);
  if (filters.query) query.set('q', filters.query);
  if (filters.limit != null) query.set('limit', String(filters.limit));
  if (filters.offset != null) query.set('offset', String(filters.offset));
  const suffix = query.size ? `?${query}` : '';
  return api<CatalogPage>(`${builderPath(campaignId)}/catalog${suffix}`, {signal});
}

export async function readCatalogKinds(campaignId: string, kinds: readonly string[], signal: AbortSignal) {
  const pages = await Promise.all(kinds.map(async kind => {
    const entries: CatalogOption[] = [];
    let offset: number | null = 0;
    while (offset != null) {
      const page = await readBuilderCatalog(campaignId, {kind, limit: 200, offset}, signal);
      entries.push(...page.entries);
      offset = page.nextOffset != null && page.nextOffset > offset ? page.nextOffset : null;
    }
    return entries;
  }));
  return pages.flat();
}

export function listDrafts(campaignId: string, signal?: AbortSignal) {
  return api<{drafts: DraftSummary[]}>(draftsPath(campaignId), {signal});
}

export function createDraft(campaignId: string, mode: DraftMode, legacyCharacterId?: string) {
  return api<Draft>(draftsPath(campaignId), {method: 'POST', body: {mode, legacyCharacterId}});
}

export function readDraft(campaignId: string, draftId: string, signal?: AbortSignal) {
  return api<Draft>(draftPath(campaignId, draftId), {signal});
}

export function saveDraft(campaignId: string, draftId: string, body: DraftChanges) {
  return api<Draft>(draftPath(campaignId, draftId), {method: 'PUT', body});
}

export function evaluateDraft(campaignId: string, draftId: string, body: DraftChanges, signal: AbortSignal) {
  return api<{evaluation?: Evaluation | null}>(`${draftPath(campaignId, draftId)}/evaluate`, {method: 'POST', body, signal});
}

export function activateDraft(campaignId: string, draftId: string, revision: number) {
  return api<Sheet>(`${draftPath(campaignId, draftId)}/activate`, {method: 'POST', body: {revision}});
}

export function readSheet(campaignId: string, characterId: string, signal?: AbortSignal) {
  return api<Sheet>(`${campaignPath(campaignId)}/characters/${encodeURIComponent(characterId)}/sheet`, {signal});
}

export function referenceKey(ref: EntryRef) {
  return `${ref.packId}/${ref.packVersion}/${ref.entryId}/${ref.revision}`;
}

export function catalogName(ref: EntryRef, options: readonly CatalogOption[], references: readonly SheetReference[] = []) {
  const key = referenceKey(ref);
  return references.find(candidate => referenceKey(candidate) === key)?.name
    ?? options.find(candidate => referenceKey(candidate.reference) === key)?.name ?? 'Voce del Compendium';
}

export function builderError(error: unknown, fallback: string) {
  if (error instanceof ApiError) {
    if (error.status === 409) return 'I dati sono cambiati. Aggiorna la vista prima di riprovare.';
    if ((error.status === 400 || error.status === 422) && error.detail) return error.detail;
  }
  return errorMessage(error, fallback);
}
