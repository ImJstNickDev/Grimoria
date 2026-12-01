import assert from 'node:assert/strict';
import test from 'node:test';
import { createPackBatch, restorePackBatch, runPackBatch } from '../src/catalog/pack-import.ts';
import { ApiError } from '../src/ui/api.ts';

const files = [new File(['é'], 'dependent.json'), new File(['abc'], 'base.json')];
const signal = new AbortController().signal;
const noProgress = () => {};
const wait = async () => {};
const staged = { status: 'staged', valid: true, errors: [] };
const queued = { status: 'queued' };
const installed = {
  status: 'installed', valid: true, errors: [], files: [0, 1].map(index => ({
    index, status: 'installed', valid: true, releaseId: `release-${index}`, alreadyInstalled: index === 1, errors: [],
  })),
};
const committed = { status: 'installed', completed: 2, total: 2, report: installed, httpStatus: 200 };

function command(path, id) {
  const prefix = `/admin/catalog/batches/${id}/`;
  assert.ok(path.startsWith(prefix), `keep the same batch ID for ${path}`);
  return path.slice(prefix.length);
}

test('uploads in picker order and holds progress below completion until the durable report confirms commit', async () => {
  const batch = createPackBatch(files);
  const commands = [];
  const progress = [];
  let polls = 0;
  const result = await runPackBatch(batch, signal, event => progress.push(event), {
    wait,
    request: async (path, body, _, uploaded) => {
      const operation = command(path, batch.id);
      commands.push(operation);
      if (uploaded) {
        const index = Number(operation.at(-1));
        assert.equal(body, files[index]);
        uploaded(index + 1);
        return staged;
      }
      if (operation === 'start') {
        assert.deepEqual(JSON.parse(body), { fileCount: 2 });
        return queued;
      }
      assert.equal(operation, 'progress');
      return polls++ ? committed : { status: 'installing', completed: 2, total: 2 };
    },
  });
  assert.deepEqual(commands, ['files/0', 'files/1', 'start', 'progress', 'progress']);
  assert.deepEqual(progress.filter(event => event.phase === 'upload').map(event => [event.loaded, event.total]), [
    [0, 5], [1, 5], [2, 5], [4, 5], [5, 5],
  ]);
  assert.deepEqual(result, installed);
  assert.deepEqual(progress.slice(-2), [
    { phase: 'activation', completed: 2, total: 2, committed: false },
    { phase: 'activation', completed: 2, total: 2, committed: true },
  ]);
});

test('returns durable missing dependency diagnostics without confirming activation', async () => {
  const diagnostic = { file: 'manifest.json', path: '/dependencies/0', code: 'missing_dependency', message: 'base 1.0.0' };
  const rejected = {
    status: 'invalid', valid: false, errors: [], files: [
      { index: 0, status: 'invalid', valid: false, errors: [diagnostic] },
      { index: 1, status: 'candidate', valid: true, alreadyInstalled: false, errors: [] },
    ],
  };
  const batch = createPackBatch(files);
  const progress = [];
  const result = await runPackBatch(batch, signal, event => progress.push(event), { wait,
    request: async (path, _, __, uploaded) => {
      if (uploaded) return staged;
      if (command(path, batch.id) === 'start') return queued;
      return { status: 'invalid', completed: 2, total: 2, report: rejected, httpStatus: 422 };
    },
  });
  assert.deepEqual(result, rejected);
  assert.equal(progress.some(event => event.phase === 'activation' && event.committed), false);
});

test('recovers a lost start response and a temporary polling failure on the same batch', async () => {
  const batch = createPackBatch(files);
  const commands = [];
  const delays = [];
  let polls = 0;
  const result = await runPackBatch(batch, signal, noProgress, {
    wait: async delay => delays.push(delay),
    request: async (path, _, __, uploaded) => {
      const operation = command(path, batch.id);
      commands.push(operation);
      if (uploaded) return staged;
      if (operation === 'start') throw new TypeError('Connection lost after starting activation');
      if (++polls === 1) throw new ApiError(503, 'unavailable');
      if (polls === 2) return { status: 'queued', completed: 0, total: 2 };
      return committed;
    },
  });
  assert.deepEqual(result, installed);
  assert.deepEqual(commands, ['files/0', 'files/1', 'start', 'progress', 'progress', 'progress']);
  assert.ok(delays.every(delay => delay > 0) && delays.length >= 2);
});

test('saves a staged batch pointer and resumes after reload without another upload', async () => {
  const batch = createPackBatch(files);
  let pointer;
  const aborted = new AbortController();
  await assert.rejects(runPackBatch(batch, aborted.signal, noProgress, {
    wait,
    onStaged: value => { pointer = value; aborted.abort(); },
    request: async (_, __, ___, uploaded) => {
      assert.equal(typeof uploaded, 'function');
      return staged;
    },
  }), { name: 'AbortError' });
  assert.deepEqual(pointer, { id: batch.id, fileCount: 2, uploadTotal: 5 });
  const resumed = restorePackBatch(JSON.parse(JSON.stringify(pointer)));
  const commands = [];
  const result = await runPackBatch(resumed, signal, noProgress, {
    wait,
    request: async (path) => { commands.push(command(path, batch.id)); return committed; },
  });
  assert.deepEqual(result, installed);
  assert.deepEqual(commands, ['progress']);
});

test('repeats a timed-out start on the same UUID if the server still reports staged files', async () => {
  const pointer = { id: '497a44f6-50cc-4982-bead-88c630dc0dae', fileCount: 2, uploadTotal: 5 };
  const commands = [];
  let starts = 0;
  const result = await runPackBatch(restorePackBatch(pointer), signal, noProgress, { wait,
    request: async path => {
      const operation = command(path, pointer.id);
      commands.push(operation);
      if (operation === 'start') {
        if (++starts === 1) throw new DOMException('Timed out', 'TimeoutError');
        return queued;
      }
      return starts === 2 ? committed : { status: 'staged', completed: 2, total: 2 };
    },
  });
  assert.deepEqual(result, installed);
  assert.deepEqual(commands, ['progress', 'start', 'progress', 'start', 'progress']);
});
