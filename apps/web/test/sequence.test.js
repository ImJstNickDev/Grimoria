import test from 'node:test';
import assert from 'node:assert/strict';
import { currentPosition, locate, estimateOffset, correction } from '../src/narrative/timeline.ts';

test('late join, seek and hold share one bounded timeline', () => {
  const segments = [{ durationMs: 1000 }, { durationMs: 2000 }];
  const state = { status: 'playing', anchorServerMs: 500, positionMs: 600, durationMs: 3000 };
  assert.equal(currentPosition(state, 450), 600);
  assert.deepEqual(locate(segments, currentPosition(state, 1000)), { index: 1, elapsed: 100 });
  assert.deepEqual(locate(segments, currentPosition(state, 9000)), { index: 1, elapsed: 2000 });
  assert.equal(currentPosition({ ...state, status: 'paused' }, 9000), 600);
});
test('clock estimation favors low delay samples and ignores a noisy round trip', () => {
  assert.equal(
    estimateOffset([
      { rtt: 10, offset: 111 },
      { rtt: 8, offset: 110 },
      { rtt: 6, offset: 109 },
      { rtt: 950, offset: 900 },
    ]),
    110,
  );
  assert.equal(correction(25).rate, 1);
  assert.ok(correction(200).rate > 1);
  assert.equal(correction(-1000).seek, true);
});
