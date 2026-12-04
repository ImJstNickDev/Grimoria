import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { templates, instantiate, presets, configurePreset, searchPrimitive } from '../src/narrative/engine/studio/catalogue.ts';
import { blankGraph, canEditStructure, portsFor, structureIssue } from '../src/narrative/engine/graph.ts';
import { DraftHistory } from '../src/narrative/engine/studio/history.ts';

const registry = JSON.parse(readFileSync(new URL('../../../contracts/narrative/registry.v1.json', import.meta.url)));
test('every template creates an independent guided graph with reachable nodes and genuine ports', () => {
  assert.equal(templates.length, 7);
  for (const template of templates) {
    const a = instantiate(template, registry), b = instantiate(template, registry);
    assert.ok(canEditStructure(a, registry), template.name);
    assert.ok(a.nodes.every(n => !b.nodes.some(m => m.id === n.id)));
    assert.ok(a.edges.every(e => portsFor(registry, a.nodes.find(n => n.id === e.from)).some(p => p.id === e.port)));
    for (let i=0; i<4; i++) assert.equal(structureIssue(a, registry), undefined);
  }
});
test('presets customize published primitives and Italian search recognizes table terms', () => {
  const roll = registry.primitives.find(p => p.id === 'roll');
  for (const word of ['dado','percezione','tiro']) assert.ok(searchPrimitive(roll, word));
  for (const preset of presets) assert.equal(configurePreset(preset, registry).op, preset.op);
});
test('advanced convergence and disconnected drafts retain all edges when inspected', () => {
  const graph = instantiate(templates[1], registry);
  const end = graph.nodes.find(n => n.op === 'end');
  const target = graph.edges.find(e => e.to !== end.id && graph.nodes.some(n => n.id === e.to && n.op === 'end'));
  target.to = end.id;
  const before = JSON.stringify(graph);
  assert.ok(structureIssue(graph, registry)); assert.equal(JSON.stringify(graph), before);
  assert.ok(structureIssue({...blankGraph(), version:2}, registry));
});
test('one continuous property edit undoes and redoes atomically and new edits invalidate redo', () => {
  const h = new DraftHistory();
  h.record('a','title',1); h.record('b','title',2); h.record('c',undefined,3);
  assert.equal(h.undo('d'),'c'); assert.equal(h.undo('c'),'a'); assert.equal(h.redo('a'),'c');
  h.record('c'); assert.equal(h.canRedo,false);
});
