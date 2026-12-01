import assert from 'node:assert/strict';
import test from 'node:test';
import { distribution, phases, summarize } from './performance-report.mjs';

test('i percentili usano il rango più vicino anche per una serie di 30 campioni', () => {
  const values = Array.from({ length: 30 }, (_, index) => 30 - index);
  assert.deepEqual(distribution(values), { count: 30, p50: 15, p95: 29, min: 1, max: 30 });
});

test('la release senza Server-Timing non produce tempi lato server sintetici', () => {
  const report = summarize([{ httpMs: 200, status: 200, serverTiming: null }]);
  assert.deepEqual(report.serverTiming, {});
  assert.equal(report.httpMs.p95, 200);
});

test('il rapporto distingue durate HTTP, durate server e righe del catalogo', () => {
  const header = 'server;dur=250.00, catalog_sql;dur=200.00, catalog_rows;desc="5038"';
  assert.deepEqual(phases(header), { server: 250, catalog_sql: 200, catalog_rows: 5038 });
  const result = summarize([{ httpMs: 350, serverTiming: header }]);
  assert.equal(result.httpMs.p95, 350);
  assert.equal(result.serverTiming.server.p95, 250);
  assert.equal(result.serverTiming.catalog_rows.p95, 5038);
});
