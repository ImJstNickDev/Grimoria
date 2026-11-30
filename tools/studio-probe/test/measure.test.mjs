import assert from 'node:assert/strict';
import { test } from 'node:test';
import { measureRoutes } from '../measure.mjs';

const sampleRate = 48_000;

function recording(...frequencies) {
  const bytes = Buffer.alloc(sampleRate * 2);
  for (let frame = 0; frame < sampleRate; frame += 1) {
    const sample = frequencies.reduce((sum, hz) => sum + Math.sin(2 * Math.PI * hz * frame / sampleRate), 0);
    bytes.writeInt16LE(Math.round(1800 * sample), frame * 2);
  }
  return bytes;
}

test('requires Program and Monitor markers on their own distinct recordings', () => {
  const program = recording(440, 660);
  const monitor = recording(997);
  assert.equal(measureRoutes(program, monitor).status, 'isolated');
  assert.equal(measureRoutes(program, Buffer.alloc(0)).status, 'missing');
  assert.equal(measureRoutes(recording(440, 997), monitor).status, 'bleed');
  assert.equal(measureRoutes(recording(), monitor).status, 'unconfirmed');
  assert.equal(measureRoutes(recording(440), monitor).status, 'unconfirmed');
});
