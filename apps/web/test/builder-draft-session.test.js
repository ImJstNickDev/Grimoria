import assert from 'node:assert/strict';
import test from 'node:test';
import { draftOnRefresh } from '../src/builder/draft-session.ts';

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
