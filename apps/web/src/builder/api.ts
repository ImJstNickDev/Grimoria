import { referenceKey } from './references.ts';
export { referenceKey } from './references.ts';
import { campaignPath } from '../campaigns/api';
import type { Character } from '../campaigns/api';
import { api, ApiError, errorMessage } from '../ui/api';
import type { ChoiceStep, WizardStep } from './step-types';
import type { Transcription } from './transcription';
import type { CharacterProfile } from './profile';

export type EntryRef = {packId: string; packVersion: string; entryId: string; revision: number};
export type SheetReference = EntryRef & {
  releaseId: string; name?: string; sourceName?: string; kind?: string; proficiencyCategory?: string;
  spellLevel?: number; castingAbility?: Ability; castingPact?: boolean;
};
export type Coin = 'cp' | 'sp' | 'ep' | 'gp' | 'pp';
export type ShopPrice = {amount: number; currency: Coin; originalAmount?: string; lotCopper?: number; quantityStep?: number};
export type StartingPurchase = {entry: EntryRef; quantity: number};
export type ShopItem = StartingPurchase & {name: string};
export type ShopSource = {source: EntryRef; items: ShopItem[]; coins: Partial<Record<Coin, number>>; copper?: number | null; notes?: string[]};
export type StartingShop = {
  sources: ShopSource[]; budgetCopper: number; spentCopper: number; remainingCopper: number;
  coins: Partial<Record<Coin, number>>; purchases: (ShopItem & {price: ShopPrice; totalCopper: number})[];
};
export type CatalogOption = {
  reference: EntryRef; name: string; kind: string; source: string; sourceName: string; edition: string; family: string; selectable?: boolean;
  thumbnailUrl?: string;
  guidedSelectable?: boolean;
  proficiencyCategory?: string;
  price?: ShopPrice | null;
};
export type BuilderOptions = CatalogOption[];
export type Ability = 'str' | 'dex' | 'con' | 'int' | 'wis' | 'cha';
export type AbilityMethod = 'point-buy' | 'physical-rolls' | 'standard-array';
export type AbilityAssignment = {method: AbilityMethod; scores: Record<Ability, number>};
export type OriginIncreases = Partial<Record<Ability, number>>;
export type OriginAbilityAllocation = {source: EntryRef; increases: OriginIncreases};
export type OriginAbilityToken = 'A' | 'B' | 'C';
export type OriginAbilityTokens = Partial<Record<OriginAbilityToken, Ability>>;
export type OriginAbilityPlan = {
  source: EntryRef; eligible: Ability[];
  combinations: {increases: OriginIncreases; choices: Record<string, string[]>}[];
};
export type ChoiceReplacement = {choiceId: string; oldOption: string; newOption: string};
export type BuildInput = {
  species?: EntryRef | null;
  background?: EntryRef | null;
  classes: EntryRef[];
  abilities?: AbilityAssignment | null;
  originAbilityAllocation?: OriginAbilityAllocation;
  originAbilityTokens?: OriginAbilityTokens;
  choices: Record<string, string[]>;
  equipped?: EntryRef[];
  purchases?: StartingPurchase[];
  hpRolls?: Record<number, number>;
  replacements?: Record<string, ChoiceReplacement>;
  profile?: CharacterProfile;
};
export type Diagnostic = {code: string; path: string; message: string; count?: number};
export type ChoiceBenefit = Benefit & {name?: string; coin?: Coin; proficiencyCategory?: string};
export type SpellPurpose = 'cantrips' | 'book' | 'prepared' | 'known';
export type SpellSchoolChoice = 'restricted' | 'unrestricted';
export type ChoiceOption = {
  id: string; entry?: EntryRef | null; name: string; label?: string; available: boolean; issues: Diagnostic[]; spellLevel?: number;
  thumbnailUrl?: string;
  source?: string; sourceName?: string; edition?: string; family?: string; historical?: boolean;
  benefits: ChoiceBenefit[]; pendingChoices: {label: string; min: number; max: number}[];
};
export type ChoiceView = {
  id: string; label: string; level: number; source: EntryRef; sourceName?: string; min: number; max: number; options: ChoiceOption[];
  spellPurpose?: SpellPurpose;
  spellSchoolChoice?: SpellSchoolChoice;
  lineage?: boolean;
  step: ChoiceStep; subclass?: boolean; selectionTrack?: string; equipment?: boolean; equipmentNote?: string; parentChoiceId?: string; parentOptionId?: string;
};
export type ReplacementView = {
  id: string; level: number; source: EntryRef; sourceName?: string; kind: 'feat' | 'spell'; options: ChoiceOption[]; candidates: ChoiceView[];
  selectionTrack?: string;
  schoolRestriction?: {eligibleOptions: string[]; unrestrictedCandidates: Record<string, string[]>};
};
export type AppliedReplacement = {id: string; level: number; source: EntryRef; removed: EntryRef; acquired: EntryRef};
export type DerivedContribution = {source: EntryRef | null; level: number | null; operation: string; amount: number; description: string; applied: boolean};
export type DerivedValue = {
  base: number; value: number; unit?: string | null; contributions: DerivedContribution[]; overrideValue?: number | null;
};
export type RuntimeStatistics = {
  values: Record<string, DerivedValue>;
  proficiencyRanks: Record<string, 'none' | 'half' | 'proficient' | 'expertise'>;
  unverifiedChecks: string[];
  defenses: {source: EntryRef; kind: 'resistance' | 'immunity' | 'vulnerability'; damageType: string | null; applicability: 'applies' | 'doesNotApply' | 'unknown'}[];
};
export type DerivedResource = {
  key: string; entry?: EntryRef | null; maximum: number; recovery?: string | null; unit?: string | null;
  spellLevel?: number | null; sources: EntryRef[];
};
export type DerivedProficiency = {key: string; entry?: EntryRef | null; sources: EntryRef[]; expertiseSources?: EntryRef[]};
export type DerivedStatistics = {
  values: Record<string, DerivedValue>; proficiencies: DerivedProficiency[]; resources: DerivedResource[]; diagnostics: Diagnostic[];
  weaponMasteries?: {entry: EntryRef; mastery: EntryRef; sources: EntryRef[]}[];
};
export type Benefit = {
  kind: 'entry' | 'proficiency' | 'expertise' | 'weaponMastery' | 'modifier' | 'resource' | 'rule';
  entry?: EntryRef | null; mastery?: EntryRef; quantity?: number;
  amount?: number; description?: string;
  modifier?: {stat: string; operation: string; value: number};
};
export type Grant = {source: EntryRef; level: number; benefit: Benefit; alsoGrantedBy?: {source: EntryRef; level: number}[]};
export type GrantedSpell = {
  entry: EntryRef; source: EntryRef; name: string; sourceName?: string; spellLevel?: number | null;
  grantPath?: string; grantLevel?: number;
};
export type ArmorMode = 'manual' | 'assisted' | 'automatic';
export type DraftPolicy = {armorClass?: number | null; acceptArmorClassSuggestion?: boolean};
export type ArmorClassPolicy = {mode: ArmorMode; rule: string; suggestedValue: number | null; appliedValue: number | null; corrected: boolean};
export type Evaluation = {
  complete: boolean;
  originChoicesNeedReview?: boolean;
  originAbilityPlan?: OriginAbilityPlan;
  references?: EntryRef[];
  choices: ChoiceView[];
  retainedChoices: Record<string, string[]>;
  replacements?: ReplacementView[];
  appliedReplacements?: AppliedReplacement[];
  alwaysPreparedSpells?: (GrantedSpell & {class: EntryRef; className?: string; releasesPreparation?: boolean})[];
  grantedSpells?: GrantedSpell[];
  issues: Diagnostic[];
  levels: {level: number; class: EntryRef; classLevel: number; hitDie?: number | null}[];
  classLevels: {class: EntryRef; level: number}[];
  subclassUnlocks?: {class: EntryRef; classLevels: number[]}[];
  speciesSizes?: string[];
  grants: Grant[];
  abilities?: (AbilityAssignment & {pointBuy?: {costs: Record<Ability, number>; spent: number; budget: number; remaining: number} | null}) | null;
  stats?: DerivedStatistics | null;
  armorClassPolicy?: ArmorClassPolicy;
  shop?: StartingShop;
};
export type DraftMode = 'guided' | 'transcription';
export type Draft = {
  wizardStep?: WizardStep | null;
  wizardReached?: WizardStep[] | null;
  multiclass?: boolean | null;
  id: string; accountId: string; mode: DraftMode; revision: number; name: string; build: BuildInput;
  targetLevel: number; transcription?: Transcription | null; evaluation?: Evaluation | null; policy?: DraftPolicy;
  legacyCharacterId?: string | null; characterId: string | null; updatedAt: string;
  discardToken?: string;
};
export type DraftChanges = Pick<Draft, 'wizardStep' | 'wizardReached' | 'multiclass' | 'revision' | 'name' | 'build' | 'targetLevel' | 'transcription' | 'policy'>;
export type DraftSummary = Pick<Draft, 'id' | 'name' | 'mode' | 'characterId' | 'legacyCharacterId' | 'updatedAt' | 'accountId'>;
export type SheetLifecycle = {
  deathState: 'alive' | 'pending' | 'finalized';
  advancement: {id: string; fromLevel: number; toLevel: number} | null;
};
export type SheetState = Partial<Transcription>;
export type SheetSpellcasting = {
  reference: EntryRef; name: string; ability: Ability; abilityName: string;
  attackBonus?: number; saveDc?: number;
};
export type Sheet = {
  mechanicsSuspended?: boolean;
  canArchiveForCatalogReview?: boolean;
  id: string; accountId: string; name: string; status: Character['status']; mode: DraftMode;
  revision: number; build: BuildInput; state: SheetState; evaluation?: Evaluation | null; references: SheetReference[];
  runtimeStatistics?: RuntimeStatistics;
  effectiveProficiencies?: DerivedProficiency[];
  history: {revision: number; actorId: string; action: string; details: Record<string, unknown>; createdAt: string}[];
  lifecycle?: SheetLifecycle;
  spellcasting?: SheetSpellcasting[];
};
export type CatalogPage = {entries: CatalogOption[]; nextOffset: number | null; configured: boolean};
type CatalogFilters = {kind?: string; query?: string; limit?: number; offset?: number; purchasable?: boolean};
const builderPath = (campaignId: string) => `${campaignPath(campaignId)}/builder`;
const draftsPath = (campaignId: string) => `${builderPath(campaignId)}/drafts`;
const draftPath = (campaignId: string, draftId: string) => `${draftsPath(campaignId)}/${encodeURIComponent(draftId)}`;

export function readBuilderCatalog(campaignId: string, filters: CatalogFilters = {}, signal?: AbortSignal) {
  const query = new URLSearchParams();
  if (filters.kind) query.set('kind', filters.kind);
  if (filters.query) query.set('q', filters.query);
  if (filters.purchasable) query.set('purchasable', 'true');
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
  return api<Draft>(draftsPath(campaignId), {
    method: 'POST',
    body: {mode, legacyCharacterId, provisional: mode === 'guided' ? true : undefined},
  });
}

export function discardProvisionalDraft(campaignId: string, draftId: string, revision: number, discardToken: string) {
  return api<void>(`${draftPath(campaignId, draftId)}/provisional`, {
    method: 'DELETE', body: {revision, discardToken},
  });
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
