import assert from 'node:assert/strict';
import test from 'node:test';
import { blankLayout, canvasPorts, connectNodes, upstreamNodes, copySelection, deleteSelection, layoutGraph, pasteSelection, boxSelection, freeNodePosition, fitCanvasViewport, canvasNodeDetails } from '../src/narrative/engine/studio/canvas-model.ts';

const node = (id, op = 'reveal', params = {}) => ({ id, op, version: 1, params });
const edge = (from, port, to) => ({ from, port, to });
const registry = { version: 1, primitives: [
  { id: 'reveal', version: 1, parameters: [], ports: [{ id: 'next', label: 'Prosegui' }] },
  { id: 'branch', version: 1, parameters: [], ports: [{ id: 'yes', label: 'Vero' }, { id: 'no', label: 'Falso' }] },
  { id: 'prompt', version: 1, parameters: [], ports: [], dynamicPorts: { parameter: 'options', prefix: 'option:' } },
  { id: 'end', version: 1, parameters: [], ports: [] },
] };
const graph = () => ({
  version: 1, registryVersion: 1, entry: 'first', variables: [],
  nodes: [node('first'), node('fork', 'branch'), node('left'), node('right'), node('end', 'end'), node('detached')],
  edges: [edge('first', 'next', 'fork'), edge('fork', 'yes', 'left'), edge('fork', 'no', 'right'), edge('right', 'next', 'end')],
});

test('layout places branches in separate lanes, downstream nodes to their right and holds positioned nodes in place', () => {
  const draft = graph();
  const anchors = { first: { x: 48, y: 120 }, detached: { x: 368, y: 120 } };
  const positions = layoutGraph(draft, registry, anchors);
  assert.deepEqual(positions.first, { x: 48, y: 120 });
  assert.deepEqual(positions.detached, { x: 368, y: 120 });
  assert.ok(positions.fork.x > positions.first.x);
  assert.equal(positions.left.x, positions.right.x);
  assert.notEqual(positions.left.y, positions.right.y);
  assert.ok(positions.end.x > positions.right.x);
  assert.notDeepEqual(positions.fork, positions.detached);
  assert.deepEqual(positions, layoutGraph(draft, registry, anchors));
});

test('ports include dynamic options and keep wired obsolete ports visible for repair', () => {
  const prompt = node('question', 'prompt', { options: [{ id: 'wait', label: 'Aspetta' }] });
  assert.deepEqual(canvasPorts(registry, prompt, [edge('question', 'option:gone', 'end')]), [
    { id: 'option:wait', label: 'Aspetta', obsolete: false, attached: false },
    { id: 'option:gone', label: 'option:gone', obsolete: true, attached: true },
  ]);
});

test('an occupied output requires explicit replacement and a cyclic edit preserves the draft', () => {
  const draft = graph();
  const link = edge('first', 'next', 'left');
  assert.deepEqual(connectNodes(draft, registry, link), { graph: draft, status: 'occupied' });
  assert.deepEqual(connectNodes(draft, registry, link, { replace: true }).graph.edges, [
    edge('first', 'next', 'left'), edge('fork', 'yes', 'left'), edge('fork', 'no', 'right'), edge('right', 'next', 'end'),
  ]);
  assert.deepEqual(connectNodes(draft, registry, edge('left', 'next', 'first')), { graph: draft, status: 'cycle' });
});

test('repair reassigns the old invalid edge without modifying sibling connections', () => {
  const draft = graph();
  draft.edges.push(edge('fork', 'stale', 'end'), edge('absent', 'next', 'right'));
  const repaired = connectNodes(draft, registry, edge('left', 'next', 'end'), { repairIndex: 4 });
  assert.equal(repaired.status, 'changed');
  assert.deepEqual(repaired.graph.edges, [
    edge('first', 'next', 'fork'), edge('fork', 'yes', 'left'), edge('fork', 'no', 'right'), edge('right', 'next', 'end'),
    edge('left', 'next', 'end'), edge('absent', 'next', 'right'),
  ]);
  assert.equal(connectNodes(draft, registry, edge('fork', 'stale', 'left')).status, 'invalid');
});

test('copy and paste remap internal links and retain relative positions without copying entry or data references', () => {
  const draft = graph();
  draft.nodes[1].params = { condition: { variable: 'word' } };
  const clip = copySelection(draft, { first: { x: 40, y: 90 }, fork: { x: 360, y: 90 } }, ['first', 'fork']);
  const result = pasteSelection(draft, blankLayout(), clip, { x: -40, y: 0 }, (id) => 'copy-' + id);
  assert.equal(result.graph.entry, 'first');
  assert.deepEqual(result.graph.edges, [...draft.edges, edge('copy-first', 'next', 'copy-fork')]);
  assert.deepEqual(result.layout.positions, { 'copy-first': { x: -40, y: 0 }, 'copy-fork': { x: 280, y: 0 } });
  assert.equal(result.graph.nodes.at(-1).params.condition.variable, 'word');
  result.graph.nodes.at(-1).params.condition.variable = 'new-word';
  assert.equal(draft.nodes[1].params.condition.variable, 'word');
});

test('deleting selected nodes removes only their incident links and clears a deleted entry', () => {
  const draft = graph();
  const layout = { ...blankLayout(), positions: { first: { x: 0, y: 0 }, fork: { x: 40, y: 0 } },
    groups: [{ id: 'one', title: 'Ramo', nodes: ['first', 'fork'], comment: 'Nota' }, { id: 'two', title: 'Fine', nodes: ['end'] }] };
  const result = deleteSelection(draft, layout, ['first', 'end']);
  assert.equal(result.graph.entry, '');
  assert.deepEqual(result.graph.nodes.map(({ id }) => id), ['fork', 'left', 'right', 'detached']);
  assert.deepEqual(result.graph.edges, [edge('fork', 'yes', 'left'), edge('fork', 'no', 'right')]);
  assert.deepEqual(result.layout.groups, [{ id: 'one', title: 'Ramo', nodes: ['fork'], comment: 'Nota' }]);
  assert.deepEqual(result.layout.positions, { fork: { x: 40, y: 0 } });
});

test('box selection includes intersected card edges at negative world coordinates', () => {
  const rect = { x: -50, y: -40, width: 65, height: 55 };
  assert.deepEqual(boxSelection(rect, new Map([
    ['edge', { x: -200, y: -30, width: 160, height: 30 }],
    ['inside', { x: -10, y: -10, width: 25, height: 30 }],
    ['outside', { x: 40, y: 10, width: 40, height: 50 }],
  ])), ['edge', 'inside']);
});

test('the default insertion point moves off existing cards while a free point stays directly under the center', () => {
  const preferred = { x: 0, y: 0 };
  const existing = [{ x: 0, y: 0, width: 232, height: 140 }];
  assert.deepEqual(freeNodePosition(preferred, []), preferred);
  assert.deepEqual(freeNodePosition(preferred, existing), { x: 0, y: 160 });
});

test('fitting a tall graph puts its top below the toolbar and keeps its bottom above the footer at mobile zoom', () => {
  const graphBounds = { x: -24, y: -66, width: 1200, height: 630 };
  const transform = fitCanvasViewport(772, 368, graphBounds);
  assert.ok(graphBounds.y * transform.zoom + transform.y >= 70);
  assert.ok((graphBounds.y + graphBounds.height) * transform.zoom + transform.y <= 302);
  assert.ok(graphBounds.x * transform.zoom + transform.x >= 24);
  assert.ok((graphBounds.x + graphBounds.width) * transform.zoom + transform.x <= 748);
});

test('roll cards identify the skill and whether the DC is reserved or public', () => {
  assert.equal(canvasNodeDetails(node('arcana', 'roll', { stat: 'arcana', dc: 15, dcVisibility: 'private' })), 'Arcano · CD 15 riservata');
  assert.equal(canvasNodeDetails(node('save', 'roll', { stat: 'wis', dc: 12, dcVisibility: 'public' })), 'Saggezza · CD 12 pubblica');
});

test('condition cards show the compared field, operator and threshold from the saved expression', () => {
  const branch = node('qualifica', 'branch', { condition: { variable: 'prova', field: 'total', operator: 'gte', value: 15 } });
  assert.equal(canvasNodeDetails(branch), 'Totale fisico è almeno 15');
  const outcome = node('esito', 'branch', { condition: { variable: 'prova', field: 'outcome', operator: 'eq', value: 'success' } });
  assert.equal(canvasNodeDetails(outcome), 'Esito è uguale a Successo');
});


test('link previews identify every cyclic target and ignore removed ports', () => {
  const draft = graph();
  draft.edges.push(edge('right', 'obsolete', 'left'));
  const blocked = upstreamNodes(draft, registry, 'left');
  assert.deepEqual(blocked, new Set(['first', 'fork', 'left']));
  for (const { id } of draft.nodes) {
    assert.equal(connectNodes(draft, registry, edge('left', 'next', id)).status === 'cycle', blocked.has(id));
  }
  assert.equal(connectNodes(draft, registry, edge('fork', 'yes', 'first')).status, 'cycle');
});
