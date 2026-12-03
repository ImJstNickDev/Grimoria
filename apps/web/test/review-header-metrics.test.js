import assert from 'node:assert/strict';
import test from 'node:test';
import { getReviewEffects } from '../review/runtime/effects-fixture.ts';
import { getHeaderMetrics, headerMetricDetails } from '../review/runtime/header-sheet-metrics.ts';

test('contextual armor and speed bonuses do not replace the ordinary header totals', () => {
  const metrics = getHeaderMetrics(getReviewEffects('many'), false);
  const details = headerMetricDetails(metrics);
  assert.deepEqual(metrics.slice(0, 3).map(metric => metric.value), ['16', '+2', '9']);
  assert.ok(details['Classe Armatura'].parts.some(part => part.value.includes('17') && part.label.includes('Guardia della radura')));
  assert.ok(details.Velocità.parts.some(part => part.value.includes('12 m') && part.label.includes('Passo della spedizione')));
});

test('the 0 HP condition takes precedence over movement bonuses in all header details', () => {
  const metrics = getHeaderMetrics(getReviewEffects('many', true), true);
  const velocity = metrics.find(metric => metric.label === 'VELOCITÀ');
  assert.equal(velocity.value, '0');
  assert.ok(velocity.detail.parts.some(part => part.label.includes('0 PF')));
  assert.ok(!velocity.detail.parts.some(part => part.value.includes('12 m')));
});

test('size resolves to species size, then uses the active effect source for a replacement', () => {
  const [base] = getHeaderMetrics([], false).filter(metric => metric.label === 'Taglia');
  assert.deepEqual([base.value, base.unit], ['M', 'Media']);
  const [affected] = getHeaderMetrics(getReviewEffects('many'), false)
    .filter(metric => metric.label === 'Taglia');
  assert.deepEqual([affected.value, affected.unit], ['L', 'Grande']);
  assert.ok(affected.detail.parts.some(part => part.label.includes('Aspetto del guardiano') && part.value.includes('Sigillo del guardiano del guado')));
  assert.ok(affected.detail.parts.some(part => part.label.includes('Elfa alta') && part.value === 'M — Media'));
});
