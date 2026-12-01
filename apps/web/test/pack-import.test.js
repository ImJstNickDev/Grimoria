import assert from 'node:assert/strict';
import test from 'node:test';
import { createPackBatch, runPackBatch } from '../src/catalog/pack-import.ts';

const files = [new File(['é'], 'dependent.json'), new File(['abc'], 'base.json')];
const signal = new AbortController().signal;
const noProgress = () => {};
const stage = { status: 'staged', valid: true, errors: [] };
const prepared = {
  status: 'candidate', valid: true, errors: [], files: [
    { index: 0, status: 'candidate', valid: true, alreadyInstalled: false, errors: [] },
    { index: 1, status: 'installed', valid: true, alreadyInstalled: true, errors: [] },
  ],
};
const installed = {
  ...prepared, status: 'installed', files: prepared.files.map(file => ({
    ...file, status: 'installed', releaseId: `release-${file.index}`,
  })),
};

test('stages files in picker order and measures upload bytes before atomic verification and installation', async () => {
  const batch = createPackBatch(files);
  const commands = [];
  const progress = [];
  const result = await runPackBatch(batch, signal, event => progress.push(event), async (path, body, _, uploaded) => {
    commands.push(path.split(`/${batch.id}/`)[1]);
    if (uploaded) {
      const index = Number(path.at(-1));
      assert.equal(body, files[index]);
      uploaded(index + 1);
      return stage;
    }
    if (path.endsWith('/progress')) return { status: 'installing', completed: 1, total: 2 };
    assert.deepEqual(JSON.parse(body), { fileCount: 2 });
    return installed;
  });
  assert.deepEqual(commands.filter(path => path !== 'progress'), ['files/0', 'files/1', 'install']);
  assert.deepEqual(progress.filter(event => event.phase === 'upload').map(event => [event.loaded, event.total]), [
    [0, 5], [1, 5], [2, 5], [4, 5], [5, 5],
  ]);
  assert.deepEqual(result, installed);
  assert.deepEqual(progress.at(-1), { phase: 'activation', completed: 2, total: 2, committed: true });
});

test('reports missing dependencies from the atomic install without confirming activation', async () => {
  const diagnostic = { file: 'manifest.json', path: '/dependencies/0', code: 'missing_dependency', message: 'base 1.0.0' };
  const rejected = {
    status: 'invalid', valid: false, errors: [], files: [
      { index: 0, status: 'invalid', valid: false, errors: [diagnostic] },
      { index: 1, status: 'candidate', valid: true, alreadyInstalled: false, errors: [] },
    ],
  };
  const batch = createPackBatch(files);
  const progress = [];
  const result = await runPackBatch(batch, signal, event => progress.push(event), async (path, _, __, uploaded) => {
    if (uploaded) return stage;
    if (path.endsWith('/progress')) return { status: 'invalid', completed: 2, total: 2 };
    assert.ok(path.endsWith('/install'));
    return rejected;
  });
  assert.deepEqual(result, rejected);
  assert.equal(progress.some(event => event.phase === 'activation' && event.committed), false);
});

test('retries an interrupted activation with the same batch and preserves the previous uploads', async () => {
  const batch = createPackBatch(files);
  const failingTransport = async (path, _, __, uploaded) => {
    if (uploaded) return stage;
    if (path.endsWith('/progress')) return { status: 'installing', completed: 2, total: 2 };
    throw new TypeError('Connection lost after starting activation');
  };
  const progress = [];
  await assert.rejects(runPackBatch(batch, signal, event => progress.push(event), failingTransport), TypeError);
  assert.equal(progress.some(event => event.phase === 'activation' && event.committed), false);
  const revisited = [];
  const result = await runPackBatch(batch, signal, noProgress, async (path, _, __, uploaded) => {
    assert.equal(uploaded, undefined);
    revisited.push(path);
    return path.endsWith('/progress') ? { status: 'installed', completed: 2, total: 2 } : installed;
  });
  assert.deepEqual(revisited.filter(path => !path.endsWith('/progress')), [`/admin/catalog/batches/${batch.id}/install`]);
  assert.deepEqual(result, installed);
});

test('publishes the server activation count while the database commit is still pending', { timeout: 2000 }, async () => {
  const batch = createPackBatch(files);
  const commit = Promise.withResolvers();
  const observed = Promise.withResolvers();
  const operation = runPackBatch(batch, signal, event => {
    if (event.phase === 'activation' && event.completed === 2 && !event.committed) observed.resolve(event);
  }, async (path, _, __, uploaded) => {
    if (uploaded) return stage;
    if (path.endsWith('/progress')) return { status: 'installing', completed: 2, total: 2 };
    return commit.promise;
  });
  assert.deepEqual(await observed.promise, { phase: 'activation', completed: 2, total: 2, committed: false });
  commit.resolve(installed);
  assert.deepEqual(await operation, installed);
});
