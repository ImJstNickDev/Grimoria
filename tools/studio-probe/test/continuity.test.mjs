import assert from 'node:assert/strict';
import { test } from 'node:test';
import { classifyDiscontinuities } from '../assets/continuity.mjs';

const warmup = { expected: 1024, actual: 1536 };
const inSignal = { expected: 16_768, actual: 16_896 };
const afterSignal = { expected: 136_960, actual: 137_088 };

function classify(gaps, total = gaps.length) {
  return classifyDiscontinuities({ discontinuities: total, discontinuityFrames: gaps }, 16_843, 136_843);
}

test('a gap that intersects audible playback fails signal continuity', () => {
  assert.deepEqual(classify([warmup, inSignal, afterSignal]), {
    beforeSignal: 1, duringSignal: 1, afterSignal: 1, signalContinuous: false,
  });
});

test('startup and tail gaps remain visible while the active signal passes', () => {
  assert.deepEqual(classify([warmup, afterSignal]), {
    beforeSignal: 1, duringSignal: 0, afterSignal: 1, signalContinuous: true,
  });
  assert.equal(classify([warmup], 17).signalContinuous, false);
});
