import type { EntryRef } from '../../builder/api';
import type { Item, Op, Preview, SpellbookCopyOperation, SpellbookCopyOption, SpellbookCopyPayment } from './api';

const pin = ({ packId, packVersion, entryId, revision }: EntryRef) => ({ packId, packVersion, entryId, revision });
const sameReference = (left: EntryRef, right: EntryRef) =>
  left.entryId === right.entryId && left.packId === right.packId &&
  left.packVersion === right.packVersion && left.revision === right.revision;

export const mayCopySpellbook = (item?: Item) => item?.gear?.spellbookRecording?.canCopy === true;

export const spellbookCopyOptions = (item: Item) =>
  mayCopySpellbook(item) ? item.gear?.spellbookRecording?.options ?? [] : [];

export function maySubmitSpellbookCopy(item: Item | undefined, isDm: boolean, operation: Op) {
  if (!mayCopySpellbook(item) || operation.kind !== 'copySpellbookSpell') return false;
  const payment = (operation as SpellbookCopyOperation).payment?.kind;
  return payment === 'wallet' || (isDm && payment === 'attestedMaterials');
}

export const spellbookCopyKey = (option: SpellbookCopyOption) =>
  JSON.stringify([option.sourceItemId, option.sourceItemRevision, pin(option.spell), option.mode]);

type Draft = {
  key: string;
  completedMinutes: number | undefined;
  payment: '' | SpellbookCopyPayment['kind'];
  reason: string;
  confirmed: boolean;
};

export function spellbookCopyOperation(item: Item, isDm: boolean, draft: Draft): SpellbookCopyOperation | null {
  const recording = item.gear?.spellbookRecording;
  const option = spellbookCopyOptions(item).find((row) => spellbookCopyKey(row) === draft.key);
  const minutes = draft.completedMinutes;
  if (!recording || !option || !draft.confirmed || minutes == null || !Number.isInteger(minutes) ||
      minutes < option.minutes || minutes > 0xffffffff) return null;
  const reason = draft.reason.trim();
  const payment: SpellbookCopyPayment | null =
    draft.payment === 'wallet' && option.walletAffordable ? { kind: 'wallet' }
    : isDm && draft.payment === 'attestedMaterials' && reason ? { kind: 'attestedMaterials', reason }
    : null;
  if (!payment) return null;
  return {
    kind: 'copySpellbookSpell', itemId: item.id, expectedItemRevision: item.revision,
    sourceItemId: option.sourceItemId, expectedSourceItemRevision: option.sourceItemRevision,
    class: pin(recording.class), spell: pin(option.spell), completedMinutes: minutes, confirmed: true, payment,
  };
}

export function spellbookCopyReview(item: Item | undefined, isDm: boolean, operation: Op, preview?: Preview) {
  if (!item || !maySubmitSpellbookCopy(item, isDm, operation)) return null;
  const command = operation as SpellbookCopyOperation;
  const choice = spellbookCopyOptions(item).find((row) =>
    row.sourceItemId === command.sourceItemId && row.sourceItemRevision === command.expectedSourceItemRevision &&
    sameReference(row.spell, command.spell));
  const details = preview?.changes?.find((row) =>
    row.kind === 'inventory.spellbook_spell_copied' && row.after.itemId === command.itemId)?.after.copyQuote;
  if (!choice || !details?.spell || details.sourceItemId !== command.sourceItemId ||
      !sameReference(details.spell, command.spell) || details.payment !== command.payment.kind ||
      details.completedMinutes !== command.completedMinutes || details.minutes == null || !details.cost ||
      (details.mode !== 'copy' && details.mode !== 'backup')) return null;
  return {
    sourceName: choice.sourceName, spellName: choice.name, destinationName: item.name,
    mode: details.mode, minutes: details.minutes, completedMinutes: details.completedMinutes,
    cost: details.cost, payment: details.payment,
  };
}
