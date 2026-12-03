import assert from 'node:assert/strict';
import test from 'node:test';
import { getReviewEffects, reviewEffectStatus } from '../review/runtime/effects-fixture.ts';
import { createBackdropDismissal, createOverlaySession } from '../src/ui/overlay-session.ts';

const pointer = (clientX, clientY = 20, options = {}) => ({
  pointerId: 1, clientX, clientY, button: 0, isPrimary: true, ...options,
});

test('only a primary press and release on the backdrop dismisses the surface', () => {
  const gesture = createBackdropDismissal();
  gesture.start(pointer(20), true);
  assert.equal(gesture.finish(pointer(22), true), true);

  gesture.start(pointer(20), true);
  assert.equal(gesture.finish(pointer(22), false), false);

  gesture.start(pointer(20), false);
  assert.equal(gesture.finish(pointer(22), true), false);

  gesture.start(pointer(20, 20, { button: 2 }), true);
  assert.equal(gesture.finish(pointer(22), true), false);
});

test('backdrop drags and cancelled touches cannot dismiss a surface', () => {
  const gesture = createBackdropDismissal();
  gesture.start(pointer(20), true);
  gesture.move(pointer(20, 40));
  assert.equal(gesture.finish(pointer(20), true), false);

  gesture.start(pointer(20), true);
  assert.equal(gesture.finish(pointer(40), true), false);

  gesture.start(pointer(20), true);
  gesture.cancel(pointer(20));
  assert.equal(gesture.finish(pointer(20), true), false);
});

test('an overlay transition closes registered surfaces while retaining sheet state', () => {
  const session = createOverlaySession();
  const sheet = { tab: 'magic', confirmedHp: 34, effectsOpen: true, pendingHp: 3 };
  session.register(() => { sheet.effectsOpen = false; });
  const unregister = session.register(() => { sheet.confirmedHp = 0; });
  session.register(() => { sheet.pendingHp = null; });
  unregister();
  session.closeTransientSurfaces();
  assert.deepEqual(sheet, { tab: 'magic', confirmedHp: 34, effectsOpen: false, pendingHp: null });
});

test('losing concentration at zero HP preserves independent effects', () => {
  const active = getReviewEffects('many');
  assert.equal(active[0].concentration, true);
  assert.deepEqual(getReviewEffects('many', true), active.slice(1));
  assert.deepEqual(getReviewEffects('none'), []);
  assert.equal(getReviewEffects('one').length, 1);
});

test('round duration appears only in combat when the fixture has rounds', () => {
  const [concentrating, ...others] = getReviewEffects('many');
  const independent = others.find(effect => effect.rounds === undefined);
  assert.equal(reviewEffectStatus(concentrating, false), 'Attivo');
  assert.match(reviewEffectStatus(concentrating, true), /^\d+ round$/);
  assert.equal(reviewEffectStatus(independent, true), 'Attivo');
});
