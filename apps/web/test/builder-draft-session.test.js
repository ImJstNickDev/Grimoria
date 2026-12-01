import assert from 'node:assert/strict';
import test from 'node:test';
import { draftOnRefresh, pruneTranscription } from '../src/builder/draft-session.ts';

const current = {draftId: 'draft-1', revision: 3, name: 'Fiamma', dirty: true};

function remote(revision) {
  return {id: 'draft-1', revision, name: 'Onda', build: {classes: [], choices: {}}, targetLevel: 1};
}

test('a newer revision after reconnect protects local edits from accidental overwrite', () => {
  const {buffer, conflicted} = draftOnRefresh(current, remote(4));
  assert.equal(buffer, current);
  assert.equal(conflicted, true);
});

test('same revision after reconnect preserves in-progress edits and supports saving', () => {
  const {buffer, conflicted} = draftOnRefresh(current, remote(3));
  assert.equal(buffer, current);
  assert.equal(conflicted, false);
});

test('a clean draft takes the latest authorized revision', () => {
  const {buffer, conflicted} = draftOnRefresh({...current, dirty: false}, remote(4));
  assert.equal(buffer.revision, 4);
  assert.equal(buffer.name, 'Onda');
  assert.equal(buffer.dirty, false);
  assert.equal(conflicted, false);
});

test('a fresh draft can open with the database default empty build', () => {
  const {buffer} = draftOnRefresh(null, {...remote(1), build: {}});
  assert.deepEqual(buffer.build, {classes: [], choices: {}});
});

test('withdrawing a reference removes linked row content and preserves independent edits', () => {
  const visible = {packId: 'pubblico', packVersion: '1.0.0', entryId: 'carro', revision: 1};
  const hidden = {...visible, entryId: 'segreto'};
  const transcription = {
    references: [visible, hidden],
    items: [{name: 'Cambio di equipaggiamento'}, {name: 'Carro', reference: visible}, {name: 'Dono segreto', reference: hidden}],
    effects: [{name: 'Effetto segreto', reference: hidden}],
    hitPoints: {current: 1, maximum: 12, temporary: 0},
  };
  const next = pruneTranscription(transcription, ref => ref === visible);
  assert.deepEqual(next.references, [visible]);
  assert.deepEqual(next.items.map(item => item.name), ['Cambio di equipaggiamento', 'Carro']);
  assert.deepEqual(next.effects, []);
  assert.deepEqual(next.hitPoints, transcription.hitPoints);
});
