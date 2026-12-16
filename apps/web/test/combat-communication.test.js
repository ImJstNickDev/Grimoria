import assert from 'node:assert/strict';
import test from 'node:test';
import {
  communicationForm, creatureCommunication, currentCombatDetail, isCommunicationNote, remainingCombatCatalogFacts,
} from '../src/combat/communication.ts';

const reference = { entryId: 'creature.fixture.messenger', releaseId: 'fixture-release', revision: 3 };
const scope = { campaignId: 'fixture-campaign', participantId: 'fixture-participant', catalogRevision: 7 };
const maritime = { target: 'language.fixture.maritime', name: 'Lingua delle maree' };
const languageNote = description => ({ name: 'Languages', description });
const catalogDetail = (statBlock, links) => ({
  id: reference.entryId,
  releaseId: reference.releaseId,
  revision: reference.revision,
  data: { statBlock },
  links,
});

test('spoken languages use the localized link for the exact authorized creature profile', () => {
  const detail = catalogDetail({ languages: [{ target: maritime.target }] }, [maritime]);
  const loaded = { ...scope, detail };
  assert.deepEqual(creatureCommunication(currentCombatDetail(loaded, scope, reference)), {
    spoken: ['Lingua delle maree'], notes: [],
  });
});

test('missing reference or changed scope cannot reuse language names or notes', () => {
  const detail = catalogDetail({
    languages: [{ target: maritime.target }],
    notes: [languageNote('Telepatia riservata.')],
  }, [maritime]);
  const loaded = { ...scope, detail };
  const empty = { spoken: [], notes: [] };
  assert.deepEqual(creatureCommunication(currentCombatDetail(loaded, scope, undefined)), empty);
  for (const change of [{ campaignId: 'other' }, { participantId: 'other' }, { catalogRevision: 8 }]) {
    assert.deepEqual(creatureCommunication(currentCombatDetail(loaded, { ...scope, ...change }, reference)), empty);
  }
  for (const change of [{ entryId: 'other' }, { releaseId: 'other' }, { revision: 4 }]) {
    assert.deepEqual(creatureCommunication(currentCombatDetail(loaded, scope, { ...reference, ...change })), empty);
  }
});

test('unresolved language identifiers and links from unrelated fields produce no spoken labels', () => {
  const detail = catalogDetail({
    languages: [{ target: 'language.fixture.private' }],
    traits: [{ name: 'Guida', entry: { target: maritime.target } }],
  }, [maritime]);
  assert.deepEqual(creatureCommunication(detail), { spoken: [], notes: [] });
  assert.deepEqual(creatureCommunication(catalogDetail({ languages: [maritime] })), { spoken: [], notes: [] });
});

test('understanding, restricted telepathy and emotion survive as notes without granting speech', () => {
  const notes = [
    'Comprende la Lingua delle maree ma non la parla.',
    'Telepatia entro 30 piedi, solo con creature che conosce.',
    'Può comunicare soltanto tramite emozioni.',
  ];
  const otherNotes = [
    { name: 'Taccuino', description: 'Una nota ordinaria.' },
    { ...languageNote('Leggi la regola.'), entry: { target: 'rule.fixture.guide' } },
    languageNote('  '),
  ];
  const entries = [...notes.map(languageNote), ...otherNotes];
  assert.deepEqual(creatureCommunication(catalogDetail({ notes: entries }, [maritime])), { spoken: [], notes });
  assert.deepEqual(entries.filter(entry => !isCommunicationNote(entry)), otherNotes);
});

test('the same language can appear in both spoken and restricted communication', () => {
  const note = 'Telepatia entro 30 piedi, solo con chi comprende la Lingua delle maree.';
  const detail = catalogDetail({ languages: [{ target: maritime.target }], notes: [languageNote(note)] }, [maritime]);
  assert.deepEqual(creatureCommunication(detail), { spoken: [maritime.name], notes: [note] });
});

test('expanded combat catalog facts keep other notes and avoid repeating language identifiers', () => {
  const ordinaryNote = { name: 'Taccuino', description: 'Una nota ordinaria.' };
  const data = {
    statBlock: {
      languages: [{ target: maritime.target }],
      notes: [languageNote('Può comunicare soltanto tramite emozioni.'), ordinaryNote],
      size: 'small',
    },
  };
  assert.deepEqual(remainingCombatCatalogFacts(data), { statBlock: { notes: [ordinaryNote], size: 'small' } });
  assert.equal(data.statBlock.languages[0].target, maritime.target);
});

test('an authorized Combat snapshot keeps its note if the catalog is unavailable', () => {
  const note = 'Può comunicare soltanto tramite emozioni.';
  const statBlock = { languages: [{ target: maritime.target }], notes: [languageNote(note)] };
  assert.deepEqual(creatureCommunication(undefined, statBlock), { spoken: [], notes: [note] });
  assert.deepEqual(creatureCommunication(undefined), { spoken: [], notes: [] });
  assert.deepEqual(creatureCommunication(catalogDetail({}, []), statBlock), { spoken: [], notes: [note] });
});

test('effective form languages use the exact form and active snapshot, while suppressed forms use the original', () => {
  const form = { entryId: 'creature.fixture.moth', packId: 'fixture.atlas', packVersion: '1.2.0', revision: 6 };
  const formLanguage = { target: 'language.fixture.moon', name: 'Lingua lunare' };
  const block = { languages: [{ target: formLanguage.target }], notes: [languageNote('Telepatia verso le falene.')] };
  const formDetail = { ...catalogDetail(block, [formLanguage]), id: form.entryId, packId: form.packId,
    version: form.packVersion, revision: form.revision };
  const original = catalogDetail({ languages: [{ target: maritime.target }] }, [maritime]);
  const projection = { form, blocksSpeech: false, retained: [] };
  const loaded = { ...scope, detail: formDetail };
  assert.equal(communicationForm(projection), form);
  assert.equal(communicationForm({ ...projection, suppressed: true }), undefined);
  assert.equal(communicationForm({ ...projection, retained: ['speech'] }), undefined);
  assert.equal(communicationForm({ ...projection, blocksSpeech: true }), undefined);
  assert.equal(currentCombatDetail(loaded, scope, { ...form, packId: 'other' }), undefined);
  assert.equal(currentCombatDetail(loaded, scope, { ...form, packVersion: '2.0.0' }), undefined);
  assert.deepEqual(creatureCommunication(currentCombatDetail(loaded, scope, form), block),
    { spoken: ['Lingua lunare'], notes: ['Telepatia verso le falene.'] });
  assert.deepEqual(creatureCommunication(original, block), { spoken: [], notes: ['Telepatia verso le falene.'] });
  assert.deepEqual(creatureCommunication(formDetail, block, true), { spoken: [], notes: ['Telepatia verso le falene.'] });
  assert.deepEqual(creatureCommunication(original, { languages: [{ target: maritime.target }] }),
    { spoken: ['Lingua delle maree'], notes: [] });
});
