import { campaignPath } from '../campaigns/api';
import { api } from '../ui/api';
import type { ArmorMode, BuildInput, ChoiceOption, ChoiceView, EntryRef, Evaluation, Grant, Sheet, SheetState } from './api';
export { builderError as dmError } from './api';
import type { MigrationPair, MigrationPreview } from './migration';

export type DeathState = 'alive' | 'pending' | 'finalized';
export type DeathAction = 'declare' | 'reverse' | 'finalize';
export type AdvancementWindow = {id: string; fromLevel: number; toLevel: number};
type Override =
  | {kind: 'feat-prerequisite'; featRef: EntryRef; reason: string}
  | {kind: 'armor-class'; value: number; reason: string};
type RecordedOverride = Override & {id: string; actorId: string; revision: number};
type OverrideCatalog = {overrides: RecordedOverride[]; featOptions: {reference: EntryRef; name: string}[]};

const characterPath = (campaignId: string, characterId: string) =>
  `${campaignPath(campaignId)}/characters/${encodeURIComponent(characterId)}`;
const armorPolicyPath = (campaignId: string) => `${campaignPath(campaignId)}/builder/policy/armor-class`;
const draftPath = (campaignId: string, draftId: string) =>
  `${campaignPath(campaignId)}/builder/drafts/${encodeURIComponent(draftId)}`;

export function changeDeath(campaignId: string, characterId: string, action: DeathAction, revision: number) {
  return api<Sheet>(`${characterPath(campaignId, characterId)}/death`, {method: 'POST', body: {action, revision}});
}

export function unlockLevel(campaignId: string, characterId: string, revision: number) {
  return api<Sheet>(`${characterPath(campaignId, characterId)}/advancement/unlock`, {method: 'POST', body: {revision}});
}

export function previewMigration(campaignId: string, characterId: string, pair: MigrationPair, signal: AbortSignal) {
  return api<MigrationPreview>(`${characterPath(campaignId, characterId)}/migration/preview`, {method: 'POST', body: pair, signal});
}

export function migrateSheet(campaignId: string, characterId: string, pair: MigrationPair, preview: MigrationPreview, selectedRefs: EntryRef[]) {
  return api<Sheet>(`${characterPath(campaignId, characterId)}/migration/apply`, {method: 'POST', body: {
    ...pair, expectedSheetRevision: preview.sheetRevision, expectedLockRevision: preview.lockRevision, selectedRefs,
  }});
}

export const readArmorMode = (campaignId: string, signal?: AbortSignal) =>
  api<{mode: ArmorMode}>(armorPolicyPath(campaignId), {signal});

export const setArmorMode = (campaignId: string, mode: ArmorMode) =>
  api<{mode: ArmorMode}>(armorPolicyPath(campaignId), {method: 'PUT', body: {mode}});

export const readOverrides = (campaignId: string, draftId: string, signal?: AbortSignal) =>
  api<OverrideCatalog>(`${draftPath(campaignId, draftId)}/overrides`, {signal});

export const addOverride = (campaignId: string, draftId: string, revision: number, entry: Override) =>
  api<RecordedOverride>(`${draftPath(campaignId, draftId)}/overrides`, {method: 'POST', body: {revision, ...entry}});

export type ReplacementView = {
  id: string;
  level: number;
  source: EntryRef;
  kind: 'feat' | 'spell';
  options: ChoiceOption[];
  candidates: ChoiceView[];
};
type AppliedReplacement = {id: string; level: number; source: EntryRef; removed: EntryRef; acquired: EntryRef};
export type AdvancementEvaluation = Evaluation & {
  replacements?: ReplacementView[];
  appliedReplacements?: AppliedReplacement[];
};
export type AdvancementInput = {revision: number; advancementId: string; build: BuildInput; constitutionModifier?: number};
export type AdvancementPreview = {
  evaluation: AdvancementEvaluation;
  state: SheetState | null;
  additions: Grant[];
  references?: {reference: EntryRef; name: string; sourceName: string}[];
};

export function previewAdvancement(campaignId: string, characterId: string, input: AdvancementInput, signal: AbortSignal) {
  return api<AdvancementPreview>(`${characterPath(campaignId, characterId)}/advancement/preview`, {method: 'POST', body: input, signal});
}

export function completeAdvancement(campaignId: string, characterId: string, input: AdvancementInput) {
  return api<Sheet>(`${characterPath(campaignId, characterId)}/advancement/complete`, {method: 'POST', body: input});
}
