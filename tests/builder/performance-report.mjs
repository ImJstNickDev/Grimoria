import assert from 'node:assert/strict';

export function phases(header) {
  const values = {};
  for (const field of header?.split(', ') ?? []) {
    const metric = /^(?<name>[a-z_]+);(?<type>dur|desc)="?(?<value>\d+(?:\.\d+)?)"?$/u.exec(field)?.groups;
    if (metric) values[metric.name] = Number(metric.value);
  }
  return values;
}

function percentile(values, proportion) {
  return values[Math.ceil(values.length * proportion) - 1];
}

export function distribution(values) {
  const sorted = values.filter(Number.isFinite).sort((a, b) => a - b);
  if (!sorted.length) return null;
  const round = value => Math.round(value * 1000) / 1000;
  return {
    count: sorted.length,
    p50: round(percentile(sorted, .5)),
    p95: round(percentile(sorted, .95)),
    min: round(sorted[0]),
    max: round(sorted.at(-1)),
  };
}

export function summarize(samples) {
  assert.ok(samples.length);
  const fields = Object.keys(samples[0]).filter(key => typeof samples[0][key] === 'number' && key !== 'status');
  const metrics = Object.fromEntries(fields.map(key => [key, distribution(samples.map(sample => sample[key]))]));
  const timings = samples.map(sample => phases(sample.serverTiming));
  const names = new Set(timings.flatMap(timing => Object.keys(timing)));
  metrics.serverTiming = Object.fromEntries([...names].map(name => [
    name, distribution(timings.map(timing => timing[name])),
  ]));
  return metrics;
}
