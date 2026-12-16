import assert from 'node:assert/strict';
import test from 'node:test';
import { spellbookCopyKey, spellbookCopyOperation, spellbookCopyOptions, spellbookCopyReview } from '../src/game/inventory/spellbook-copy.ts';

const ref = (entryId, revision) => ({ packId: 'test.spellbooks', packVersion: '1.0.0', entryId, revision });
const mage = ref('class.test.mage', 3);
const spell = ref('spell.test.rain', 2);
const option = {
  sourceItemId: 'book-source', sourceItemRevision: 7, sourceName: 'Grimorio di viaggio',
  spell, name: 'Pioggia', spellLevel: 1, mode: 'copy', minutes: 120, cost: { gp: 50 }, walletAffordable: true,
};
const backup = { ...option, sourceItemId: 'book-reserve-source', mode: 'backup', minutes: 60, cost: { gp: 10 } };
const item = {
  id: 'book-destination', name: 'Grimorio nuovo', revision: 12, description: '', quantity: 1, properties: [],
  gear: { spellbookRecording: { class: mage, canCopy: true, copiedSpells: [], options: [option, backup] } },
};
const readOnly = { ...item, gear: { spellbookRecording: { ...item.gear.spellbookRecording, canCopy: false } } };
const draft = { key: spellbookCopyKey(option), completedMinutes: 125, payment: 'wallet', reason: '', confirmed: true };

test('only the authorized projection can supply the selected spell and book revisions', () => {
  assert.deepEqual(spellbookCopyOptions(readOnly), []);
  assert.equal(spellbookCopyOperation(readOnly, false, draft), null);
  assert.equal(spellbookCopyOperation(readOnly, true, draft), null);
  assert.equal(spellbookCopyOperation(item, true, { ...draft, key: 'unknown' }), null);
  assert.equal(spellbookCopyOperation(item, true, {
    ...draft, key: spellbookCopyKey({ ...option, sourceItemRevision: 8 }),
  }), null);
  assert.deepEqual(spellbookCopyOperation(item, false, draft), {
    kind: 'copySpellbookSpell', itemId: 'book-destination', expectedItemRevision: 12,
    sourceItemId: 'book-source', expectedSourceItemRevision: 7, class: mage, spell,
    completedMinutes: 125, confirmed: true, payment: { kind: 'wallet' },
  });
  const reserved = spellbookCopyOperation(item, true, { ...draft, key: spellbookCopyKey(backup), completedMinutes: 60 });
  assert.equal(reserved.sourceItemId, 'book-reserve-source');
  assert.equal(reserved.completedMinutes, 60);
});

test('a command requires completed minutes, confirmation and a payment option', () => {
  for (const completedMinutes of [undefined, 119, 130.5, 4294967296]) {
    assert.equal(spellbookCopyOperation(item, true, { ...draft, completedMinutes }), null);
  }
  assert.equal(spellbookCopyOperation(item, true, { ...draft, confirmed: false }), null);
  assert.equal(spellbookCopyOperation(item, true, { ...draft, payment: '' }), null);
  const unaffordable = { ...option, walletAffordable: false };
  const book = { ...item, gear: { spellbookRecording: { ...item.gear.spellbookRecording, options: [unaffordable] } } };
  assert.equal(spellbookCopyOperation(book, false, draft), null);
  const attested = { ...draft, payment: 'attestedMaterials', reason: '   ' };
  assert.equal(spellbookCopyOperation(book, true, attested), null);
  assert.equal(spellbookCopyOperation(book, false, { ...attested, reason: 'Inchiostro consumato al tavolo' }), null);
  const copy = spellbookCopyOperation(book, true, { ...attested, reason: '  Inchiostro consumato al tavolo  ' });
  assert.deepEqual(copy.payment, { kind: 'attestedMaterials', reason: 'Inchiostro consumato al tavolo' });
  assert.equal('cost' in copy, false);
});

test('a player’s wallet preview uses the verified quote and excludes privileged details', () => {
  const command = spellbookCopyOperation(item, false, draft);
  const details = {
    sourceItemId: option.sourceItemId, spell, mode: 'copy', minutes: 90, completedMinutes: 125,
    cost: { gp: 40 }, payment: 'wallet',
  };
  const preview = { changes: [{
    kind: 'inventory.spellbook_spell_copied', after: { itemId: item.id, itemRevision: 13, copyQuote: details,
      _dmDetails: { materialNotes: 'Il tavolo risolve questo dettaglio in privato' } },
  }] };
  assert.equal(spellbookCopyReview(readOnly, false, command, preview), null);
  assert.equal(spellbookCopyReview(item, false, command, {}), null);
  assert.equal(spellbookCopyReview(item, false, { ...command, sourceItemId: 'wrong-book' }, preview), null);
  assert.equal(spellbookCopyReview(item, false, { ...command, spell: ref(spell.entryId, 3) }, preview), null);
  assert.equal(spellbookCopyReview(item, false, { ...command, payment: { kind: 'attestedMaterials' } }, preview), null);
  assert.deepEqual(spellbookCopyReview(item, false, command, preview), {
    sourceName: option.sourceName, spellName: option.name, destinationName: item.name,
    mode: 'copy', minutes: 90, completedMinutes: 125, cost: { gp: 40 }, payment: 'wallet',
  });
});

test('the Dungeon Master can review an attested payment without wallet balances', () => {
  const command = spellbookCopyOperation(item, true, { ...draft, payment: 'attestedMaterials', reason: 'Materiali attestati' });
  const preview = { changes: [{ kind: 'inventory.spellbook_spell_copied', after: { itemId: item.id, copyQuote: {
    sourceItemId: option.sourceItemId, spell, mode: 'copy', minutes: 120, completedMinutes: 125,
    cost: { gp: 50 }, payment: 'attestedMaterials',
  } } }] };
  assert.equal(spellbookCopyReview(item, false, command, preview), null);
  assert.equal(spellbookCopyReview(item, true, command, preview).payment, 'attestedMaterials');
});
