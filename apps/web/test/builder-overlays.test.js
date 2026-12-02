import assert from 'node:assert/strict';
import test from 'node:test';
import { placeTooltip } from '../src/builder/overlays/tooltip-position.ts';

import { createTooltipCoordinator } from '../src/builder/overlays/tooltip-coordinator.ts';
const viewport = { left: 0, top: 0, width: 360, height: 800 };
const tooltip = { width: 224, height: 64 };

function anchor(left, top, width = 64, height = 40) {
  return { left, top, right: left + width, bottom: top + height };
}

test('centers a tooltip below its trigger when there is room', () => {
  assert.deepEqual(placeTooltip(anchor(148, 32), tooltip, viewport), {
    left: 68, top: 80, side: 'below', origin: 112,
  });
});

test('flips at the bottom and keeps the tooltip inside a shifted zoom viewport', () => {
  assert.deepEqual(placeTooltip(anchor(510, 640), tooltip, { left: 256, top: 256, width: 320, height: 428 }), {
    left: 344, top: 568, side: 'above', origin: 198,
  });
});

test('keeps content on screen even when neither side has room', () => {
  const viewport = { left: 20, top: 80, width: 260, height: 108 };
  assert.deepEqual(placeTooltip(anchor(21, 100), { width: 244, height: 84 }, viewport), {
    left: 28, top: 96, side: 'below', origin: 25,
  });
});

test('hides the tooltip once its trigger has left the visible viewport', () => {
  assert.equal(placeTooltip(anchor(12, -48), tooltip, viewport), null);
  assert.equal(placeTooltip(anchor(400, 40), tooltip, viewport), null);
});

test('the active preview follows intention and returns to a still focused card', () => {
  const coordinator = createTooltipCoordinator();
  const focus = Symbol('focused card');
  const hover = Symbol('hovered card');
  const changes = [];
  const setFocus = active => changes.push([focus, active]);
  const setHover = active => changes.push([hover, active]);
  coordinator.offer(focus, { order: 1, ready: true, dismiss() {}, setActive: setFocus });
  coordinator.offer(hover, { order: 2, ready: false, dismiss() {}, setActive: setHover });
  assert.deepEqual(changes, [[focus, true]]);
  coordinator.offer(hover, { order: 2, ready: true, dismiss() {}, setActive: setHover });
  assert.deepEqual(changes, [[focus, true], [focus, false], [hover, true]]);
  coordinator.withdraw(hover);
  assert.deepEqual(changes, [[focus, true], [focus, false], [hover, true], [hover, false], [focus, true]]);
});

test('Escape dismisses active and pending previews together', () => {
  const coordinator = createTooltipCoordinator();
  const dismissed = [];
  const activeChanges = [];
  coordinator.offer(Symbol('focused card'), { order: 1, ready: true, dismiss: () => dismissed.push('focus'),
    setActive: active => activeChanges.push(['focus', active]) });
  coordinator.offer(Symbol('hovered card'), { order: 2, ready: false, dismiss: () => dismissed.push('hover'),
    setActive: active => activeChanges.push(['hover', active]) });
  coordinator.dismissAll();
  assert.deepEqual(dismissed, ['focus', 'hover']);
  assert.deepEqual(activeChanges, [['focus', true], ['focus', false]]);
});
