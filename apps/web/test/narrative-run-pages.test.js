import assert from 'node:assert/strict';
import test from 'node:test';
import { mergeRunPages } from '../src/narrative/engine/run-pages.ts';

const run = (id, revision) => ({ id, revision });

test('merging staff run pages keeps their order and the latest projection of an overlapping run', () => {
  const latest = [run('a', 8), run('b', 6)];
  const previous = [run('b', 2), run('c', 1)];
  const next = [run('c', 3), run('d', 1)];
  assert.deepEqual(mergeRunPages(latest, previous, next), [run('a', 8), run('b', 6), run('c', 3), run('d', 1)]);
  assert.deepEqual(previous, [run('b', 2), run('c', 1)]);
});
