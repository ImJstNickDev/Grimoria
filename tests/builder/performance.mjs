import assert from 'node:assert/strict';
import { writeFile } from 'node:fs/promises';
import { cpus, platform, release, totalmem } from 'node:os';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { chromium } from 'playwright-core';
import { calibrateNetwork, installBuilderProbe, measure } from './performance-browser.mjs';
import { summarize } from './performance-report.mjs';

function integer(name, fallback) {
  const value = Number(process.env[name] ?? fallback);
  assert.ok(Number.isInteger(value) && value >= 0, name);
  return value;
}

const origin = new URL(process.env.GRIMORIA_PUBLIC_ORIGIN);
assert.ok(['127.0.0.1', '[::1]'].includes(origin.hostname), 'Il benchmark usa un’istanza locale QA');
const trials = integer('GRIMORIA_BUILDER_PERFORMANCE_TRIALS', 30);
const warmup = integer('GRIMORIA_BUILDER_PERFORMANCE_WARMUP', 2);
const rttMs = integer('GRIMORIA_BUILDER_PERFORMANCE_RTT', 80);
const extraEntries = integer('GRIMORIA_BUILDER_PERFORMANCE_ENTRIES', 0);
const activations = integer('GRIMORIA_BUILDER_PERFORMANCE_ACTIVATIONS', 1);
const requestedActions = process.env.GRIMORIA_BUILDER_PERFORMANCE_ACTIONS?.split(',');
const fixture = process.env.GRIMORIA_BUILDER_PERFORMANCE_FIXTURE;
const output = process.env.GRIMORIA_BUILDER_PERFORMANCE_OUTPUT;
const expectTiming = process.env.GRIMORIA_BUILDER_PERFORMANCE_REQUIRE_TIMING === '1';
assert.ok(trials > 0 && activations > 0);

const browser = await chromium.launch({ executablePath: process.env.GRIMORIA_BUILDER_BROWSER });
try {
  const fixtureModule = fixture ? pathToFileURL(resolve(fixture)).href : './performance-fixture.mjs';
  const { prepare } = await import(fixtureModule);
  // Install the probe into each new context before any application code loads.
  const provisioner = {
    newContext: async options => {
      const context = await browser.newContext({
        ...options,
        viewport: { width: 820, height: 1180 },
        hasTouch: true,
        isMobile: true,
        serviceWorkers: 'block',
      });
      await context.addInitScript(installBuilderProbe);
      return context;
    },
  };
  const { profile, actions } = await prepare({ browser: provisioner, origin: origin.origin, rttMs, extraEntries, activations });
  const selected = actions.filter(action => !requestedActions || requestedActions.includes(action.name));
  if (requestedActions) assert.equal(selected.length, new Set(requestedActions).size, 'Azione sconosciuta');

  const result = {
    profile, extraEntries, rttMs, trials, warmup, activations,
    server: process.env.GRIMORIA_BUILDER_PERFORMANCE_LABEL ?? 'local',
    browser: browser.version(),
    host: { platform: platform(), kernel: release(), cpu: cpus()[0]?.model, logicalCpus: cpus().length, ramBytes: totalmem() },
    actions: {},
  };
  for (const action of selected) {
    await action.before?.();
    const samples = [];
    const warmupSamples = [];
    const count = action.trials ?? trials;
    const discard = action.warmup ?? warmup;
    for (let index = 0; index < count + discard; index++) {
      const { target, ...options } = await action.measurement(index);
      result.networkCalibration ??= await calibrateNetwork(action.page);
      const sample = await measure(action.page, target, options);
      if (index < discard) warmupSamples.push(sample);
      else samples.push(sample);
      await action.after?.();
    }
    await action.done?.();
    const metrics = summarize(samples);
    if (expectTiming) assert.equal(metrics.serverTiming.server?.count, count, action.name);
    result.actions[action.name] = { discardedWarmup: discard, warmupSamples, metrics, samples };
    const { feedbackMs, confirmedMs, httpMs, serverTiming } = metrics;
    process.stderr.write(`${action.name} · ${count} · p95 riscontro ${feedbackMs.p95} ms · conferma ${confirmedMs.p95} ms · HTTP ${httpMs.p95} ms · server ${serverTiming.server?.p95 ?? '—'} ms\n`);
  }
  const json = JSON.stringify(result, null, 2) + '\n';
  if (output) await writeFile(output, json, { mode: 0o600 });
  else process.stdout.write(json);
} finally {
  await browser.close();
}
