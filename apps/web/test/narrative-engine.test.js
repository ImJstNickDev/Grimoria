import assert from 'node:assert/strict';
import test from 'node:test';
import { canEditStructure, conditionUses, connectSync, duplicateBlock, isGraphShape, insertBlock, moveBlock, removeBlock, renameCondition, reorderBlock } from '../src/narrative/engine/graph.ts';
import { blankContent, contentPayload } from '../src/narrative/model.ts';

const node = (id, op = 'reveal', params = {}) => ({ id, op, version: 1, params });
const edge = (from, port, to) => ({ from, port, to });
const graph = () => ({
  version: 1, registryVersion: 1, entry: 'first', variables: [],
  nodes: [node('first'), node('fork', 'branch'), node('left'), node('right'), node('finish', 'end')],
  edges: [edge('first', 'next', 'fork'), edge('fork', 'yes', 'left'), edge('fork', 'no', 'right'), edge('right', 'next', 'finish')],
});
const registry = { version: 1, primitives: [
  { id: 'reveal', version: 1, ports: [{ id: 'next' }] },
  { id: 'branch', version: 1, ports: [{ id: 'yes' }, { id: 'no' }] },
  { id: 'end', version: 1, ports: [] },
] };

test('insert keeps the old continuation on the selected port and retains the original graph', () => {
  const before = graph();
  const after = insertBlock(before, { from: 'first', port: 'next' }, node('new'), 'next');
  assert.deepEqual(after.edges, [edge('fork', 'yes', 'left'), edge('fork', 'no', 'right'), edge('right', 'next', 'finish'), edge('first', 'next', 'new'), edge('new', 'next', 'fork')]);
  assert.deepEqual(before, graph());
});

test('a move across branches preserves the chain at the source and refuses a descendant destination', () => {
  const before = graph();
  const after = moveBlock(before, 'right', { from: 'left', port: 'next' }, 'next');
  assert.deepEqual(after.edges, [edge('first', 'next', 'fork'), edge('fork', 'yes', 'left'), edge('fork', 'no', 'finish'), edge('left', 'next', 'right')]);
  assert.equal(moveBlock(before, 'fork', { from: 'left', port: 'next' }), before);
});

test('moving a branching group in front of an occupied port keeps both old and moved paths', () => {
  const before = graph();
  const start = insertBlock(before, { from: 'left', port: 'next' }, node('inner', 'branch'), 'yes');
  const populated = insertBlock(start, { from: 'inner', port: 'no' }, node('nested'), 'next');
  assert.equal(moveBlock(populated, 'inner', { from: 'fork', port: 'no' }), populated);
});

test('duplicating an arm creates fresh IDs and keeps the original parameter object independent', () => {
  const before = graph();
  before.nodes[2].params = { text: 'Indizio' };
  const after = duplicateBlock(before, 'fork', { from: 'left', port: 'next' }, undefined, (id) => 'copy-' + id);
  assert.deepEqual(after.edges.slice(-4), [edge('left', 'next', 'copy-fork'), edge('copy-fork', 'yes', 'copy-left'), edge('copy-fork', 'no', 'copy-right'), edge('copy-right', 'next', 'copy-finish')]);
  after.nodes.find((item) => item.id === 'copy-left').params.text = 'Altro';
  assert.equal(before.nodes[2].params.text, 'Indizio');
});

test('reordering neighboring sequential blocks reconnects both surrounding nodes', () => {
  const before = graph();
  const inserted = insertBlock(before, { from: 'first', port: 'next' }, node('second'), 'next');
  const after = reorderBlock(inserted, 'first', 'second', 'next', 'next');
  assert.equal(after.entry, 'second');
  assert.deepEqual(after.edges.slice(-2), [edge('second', 'next', 'first'), edge('first', 'next', 'fork')]);
  assert.equal(inserted.entry, 'first');
});

test('removing a single step preserves the following branch', () => {
  const after = removeBlock(graph(), 'first', 'next');
  assert.equal(after.entry, 'fork');
  assert.equal(after.nodes.length, 4);
  assert.deepEqual(after.edges, graph().edges.slice(1));
});

test('the guided editor refuses shared destinations, cycles and detached content without changing the model', () => {
  const original = graph();
  assert.equal(canEditStructure(original, registry), true);
  for (const extra of [edge('left', 'next', 'finish'), edge('left', 'next', 'first')]) {
    const candidate = { ...original, edges: [...original.edges, extra] };
    assert.equal(canEditStructure(candidate, registry), false);
    assert.equal(candidate.edges.at(-1), extra);
  }
  assert.equal(canEditStructure({ ...original, nodes: [...original.nodes, node('orphan')] }, registry), false);
});

test('an experience saves its unmodified canonical graph as library content', () => {
  const experience = graph();
  assert.deepEqual(contentPayload({ ...blankContent(), title: ' La porta ', kind: 'experience', experience }), {
    kind: 'experience', title: 'La porta', experience, markdown: '', assetIds: [], references: [],
  });
});


test('guided branches share a convergence without deleting the sibling path', () => {
  const original = graph();
  const recorded = {
    ...original,
    nodes: [...original.nodes, node('join', 'sync')],
    edges: [...original.edges.filter((item) => item.to !== 'finish'), edge('right', 'next', 'join'), edge('join', 'next', 'finish')],
  };
  const withConvergence = { ...registry, primitives: [...registry.primitives, { id: 'sync', version: 1, ports: [{ id: 'next' }] }] };
  const linked = connectSync(recorded, withConvergence, { from: 'left', port: 'next' }, 'join');
  assert.deepEqual(linked.edges.at(-1), edge('left', 'next', 'join'));
  const after = removeBlock(linked, 'left', 'next');
  assert.deepEqual(after.edges, [edge('first', 'next', 'fork'), edge('fork', 'no', 'right'), edge('right', 'next', 'join'), edge('join', 'next', 'finish'), edge('fork', 'yes', 'join')]);
  assert.equal(canEditStructure(after, withConvergence), true);
});

test('renaming a variable updates nested conditions and leaves arbitrary comparison values unchanged', () => {
  const original = { operator: 'and', conditions: [{ variable: 'old', operator: 'exists' }, { operator: 'or', conditions: [{ variable: 'another', operator: 'eq', value: 'old' }, { variable: 'old', operator: 'eq', field: 'total', value: 15 }] }] };
  assert.equal(conditionUses(original, 'old'), true);
  assert.equal(conditionUses(original, 'value'), false);
  const updated = renameCondition(original, 'old', 'new');
  assert.equal(conditionUses(updated, 'old'), false);
  assert.equal(updated.conditions[1].conditions[0].value, 'old');
  assert.deepEqual(updated.conditions[1].conditions[1], { variable: 'new', operator: 'eq', field: 'total', value: 15 });
});


test('inspection tolerates malformed draft graphs and keeps recognizable future structures', () => {
  assert.equal(isGraphShape(null), false);
  assert.equal(isGraphShape({ ...graph(), nodes: [null] }), false);
  assert.equal(isGraphShape({ ...graph(), nodes: [node('known', 'reveal', null)] }), false);
  const future = { ...graph(), version: 2, extra: { text: 'Indizio non rappresentabile' } };
  assert.equal(isGraphShape(future), true);
  assert.equal(canEditStructure(future, registry), false);
  assert.equal(future.extra.text, 'Indizio non rappresentabile');
});
