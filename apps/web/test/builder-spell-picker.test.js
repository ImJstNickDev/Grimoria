import assert from 'node:assert/strict';
import test from 'node:test';
import { eligibleSpellOptions, changeSpellSelection, spellPools, poolCandidates, replacementOptions } from '../src/builder/steps/spell-picker.ts';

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

test('a subclass spellbook shares ownership without pooling its quota into the class', () => {
  const wizard = {...choice, id: 'wizard-book', selectionTrack: 'wizard/book', spellPurpose: 'book'};
  const savant = {...wizard, id: 'school-book', source: reference('subclass.school'), options: [{...eligible, id: 'school-fire'}]};
  const {pools} = spellPools([wizard, savant], entry => entry.entryId);
  assert.equal(pools.length, 2);
  const picks = { 'school-book': ['school-fire'] };
  const catalog = poolCandidates(pools[0], picks, [wizard, savant], entry => entry.entryId);
  assert.equal(catalog.get(eligible.entry.entryId).targets.length, 0);
  assert.deepEqual(catalog.get(lightning.entry.entryId).targets.map(target => target.optionId), [lightning.id]);
});

test('school-restricted and unrestricted quotas share ownership but keep distinct pickers', () => {
  const restricted = {...choice, id: 'restricted', label: 'Scuole ammesse', spellPurpose: 'known',
    spellSchoolChoice: 'restricted', options: [eligible]};
  const unrestricted = {...restricted, id: 'unrestricted', label: 'Qualsiasi scuola',
    spellSchoolChoice: 'unrestricted', options: [eligible, lightning]};
  const {pools} = spellPools([restricted, unrestricted], entry => entry.entryId);
  assert.deepEqual(pools.map(pool => pool.label), ['Scuole ammesse', 'Qualsiasi scuola']);
  const picked = {[restricted.id]: [eligible.id]};
  const candidates = poolCandidates(pools[1], picked, [restricted, unrestricted], entry => entry.entryId);
  assert.equal(candidates.get(eligible.entry.entryId).targets.length, 0);
  assert.equal(candidates.get(lightning.entry.entryId).targets.length, 1);
});

test('replacement schools depend on the exact origin of the repertoire slot', () => {
  const alternatives = {
    options: [eligible, ineligible, lightning],
    schoolRestriction: {eligibleOptions: [eligible.id], unrestrictedCandidates: {'previous-replacement': [lightning.id]}},
  };
  assert.deepEqual(replacementOptions(alternatives, 'ordinary-gain', lightning), [eligible]);
  assert.deepEqual(replacementOptions(alternatives, 'previous-replacement', lightning), [eligible, ineligible]);
});
