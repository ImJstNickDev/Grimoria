import { campaignPath } from '../campaigns/api';
import { api } from '../ui/api';
import type { ArmorMode, BuildInput, EntryRef, Evaluation, Grant, Sheet, SheetState } from './api';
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

type GrantPin = {releaseId: string; entryId: string; revision: number};
export type OperationalGrant = {
  source: GrantPin; target: GrantPin; sourceName: string; targetName: string;
  sourceLevel?: number | null; grantNumber?: number | null;
  path: string; available: boolean; revealed: boolean;
};
export type OperationalGrants = {
  characterId: string; sheetRevision: number; recipientEpoch: string; grants: OperationalGrant[];
};
export const readOperationalGrants = (campaignId: string, characterId: string, signal?: AbortSignal) =>
  api<OperationalGrants>(`${characterPath(campaignId, characterId)}/catalog/operational-grants`, {signal});

export const setOperationalGrant = (campaignId: string, characterId: string, page: OperationalGrants, grant: OperationalGrant) =>
  api<{receiptId: string | null; revealed: boolean}>(`${characterPath(campaignId, characterId)}/catalog/operational-grants`, {
    method: 'PUT', body: {source: grant.source, target: grant.target, path: grant.path,
      revealed: !grant.revealed, expectedSheetRevision: page.sheetRevision, expectedRecipientEpoch: page.recipientEpoch},
  });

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

export type LegacyPrintingScope = {kind: 'draft'; id: string} | {kind: 'advancement'; id: string; window: string};
export type LegacyPrintingOperation = {kind: 'authorize'; reference: EntryRef; reason: string} | {kind: 'revoke'; id: string};
export type LegacyPrintingPage = {
  revision: number;
  membershipEpoch: string;
  advancementId: string | null;
  enabled: boolean;
  classPlanRequired: boolean;
  printings: {releaseId: string; reference: EntryRef; name: string; edition: string}[];
  decisions: {id: string; actorId: string; reference: EntryRef; name: string | null; reason: string; revoked: boolean}[];
};
const legacyPrintingPath = (campaignId: string, scope: LegacyPrintingScope) => scope.kind === 'draft'
  ? `${draftPath(campaignId, scope.id)}/legacy-feat-printings`
  : `${characterPath(campaignId, scope.id)}/advancement/legacy-feat-printings`;

export const readLegacyPrintings = (campaignId: string, scope: LegacyPrintingScope, signal?: AbortSignal) =>
  api<LegacyPrintingPage>(legacyPrintingPath(campaignId, scope), {signal});

export const changeLegacyPrinting = (campaignId: string, scope: LegacyPrintingScope, page: LegacyPrintingPage, operation: LegacyPrintingOperation) =>
  api<LegacyPrintingPage>(legacyPrintingPath(campaignId, scope), {method: 'POST', body: {
    revision: page.revision, expectedMembershipEpoch: page.membershipEpoch,
    advancementId: scope.kind === 'advancement' ? scope.window : null, operation,
  }});

type LanguagePermissionPin = {
  permission: {choiceId: string; optionId: string; source: EntryRef; language: EntryRef};
  sourceReleaseId: string;
  languageReleaseId: string;
};
export type LanguagePermissionOperation =
  | ({kind: 'authorize'; reason: string} & LanguagePermissionPin)
  | {kind: 'revoke'; id: string};
export type LanguagePermissionPage = {
  revision: number;
  membershipEpoch: string;
  candidates: (LanguagePermissionPin & {choiceName: string; languageName: string})[];
  decisions: (LanguagePermissionPin & {id: string; reason: string; revoked: boolean})[];
};
const languagePermissionPath = (campaignId: string, draftId: string) =>
  `${draftPath(campaignId, draftId)}/language-permissions`;
export const readLanguagePermissions = (campaignId: string, draftId: string, signal?: AbortSignal) =>
  api<LanguagePermissionPage>(languagePermissionPath(campaignId, draftId), {signal});
export const changeLanguagePermission = (campaignId: string, draftId: string, page: LanguagePermissionPage, operation: LanguagePermissionOperation) =>
  api<LanguagePermissionPage>(languagePermissionPath(campaignId, draftId), {method: 'POST', body: {
    revision: page.revision, expectedMembershipEpoch: page.membershipEpoch, operation,
  }});

export type AdvancementInput = {revision: number; advancementId: string; build: BuildInput; constitutionModifier?: number};
export type AdvancementPreview = {
  evaluation: Evaluation;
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
