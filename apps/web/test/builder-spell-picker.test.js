import assert from 'node:assert/strict';
import test from 'node:test';
import { eligibleSpellOptions, changeSpellSelection } from '../src/builder/steps/spell-picker.ts';

const reference = (entryId) => ({packId: 'demo', packVersion: '1.0.0', entryId, revision: 1});
const option = (id, name, available) => ({
  id, name, available, entry: reference('spell.' + id),
  issues: available ? [] : [{code: 'prerequisite', path: '/choices', message: 'Aggiungi prima al libro.'}],
});
const eligible = option('fire', 'Sfera di fuoco', true);
const ineligible = option('ice', 'Sfera di ghiaccio', false);
const lightning = option('lightning', 'Elettricità', true);
const choice = {
  id: 'wizard-prepared', label: 'Incantesimi preparati', level: 1, source: reference('class.wizard'),
  step: 'spells', selectionTrack: 'wizard/prepared', min: 1, max: 1,
  options: [eligible, ineligible, lightning],
};

test('search exposes only named spells available to the evaluated choice', () => {
  assert.deepEqual(eligibleSpellOptions(choice.options, 'sfera'), [eligible]);
  assert.deepEqual(eligibleSpellOptions(choice.options, 'ghiaccio'), []);
  assert.deepEqual(eligibleSpellOptions(choice.options, ' elettricita '), [lightning]);
});

test('selection refuses unavailable, unknown, and over-limit additions while allowing stale removal', () => {
  assert.deepEqual(changeSpellSelection(choice, [], eligible.id), ['fire']);
  assert.equal(changeSpellSelection(choice, [], ineligible.id), undefined);
  assert.equal(changeSpellSelection(choice, [], 'outside-this-group'), undefined);
  assert.equal(changeSpellSelection(choice, ['fire'], lightning.id), undefined);
  assert.deepEqual(changeSpellSelection(choice, ['outside-this-group'], 'outside-this-group'), []);
});

test('eligible spells sort trucchetti before progressively higher spell levels', () => {
  const second = {...eligible, spellLevel: 2};
  const first = {...lightning, spellLevel: 1};
  const cantrip = {...option('light', 'Luce', true), spellLevel: 0};
  assert.deepEqual(eligibleSpellOptions([second, first, cantrip]), [cantrip, first, second]);
});
