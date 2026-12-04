import { newCommandId } from '../../game/command.ts';

export type Parameter = {
  id: string;
  label: string;
  type: string;
  required?: boolean;
  description?: string;
  maxLength?: number;
  minimum?: number;
  maximum?: number;
  values?: { id: string; label: string }[];
  default?: unknown;
};
export type Port = { id: string; label: string };
export type Primitive = {
  id: string;
  version: 1;
  label: string;
  description: string;
  category: string;
  parameters: Parameter[];
  ports: Port[];
  dynamicPorts?: { parameter: string; prefix: string; when?: Record<string, unknown[]> };
  conditionalPorts?: { id: string; parameter: string; equals?: unknown; required?: boolean }[];
};
export type Registry = { version: 1; primitives: Primitive[]; categories?: { id: string; label: string }[] };
export type Block = { id: string; op: string; version: number; params: Record<string, unknown> };
export type Edge = { from: string; port: string; to: string };
export type Slot = Pick<Edge, 'from' | 'port'> | null;
export type Variable = {
  id: string;
  type: 'text' | 'integer' | 'number' | 'boolean' | 'choice' | 'choiceSet' | 'choices' | 'rollResult' | 'reference';
  scope: 'group' | 'player';
  initial?: string | number | boolean | string[] | Record<string, unknown>;
};
export type Graph = {
  version: number;
  registryVersion: number;
  entry: string;
  nodes: Block[];
  edges: Edge[];
  variables: Variable[];
};
export type Option = { id: string; label: string };

export const blankGraph = (): Graph => ({ version: 1, registryVersion: 1, entry: '', nodes: [], edges: [], variables: [] });

function object(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === 'object' && !Array.isArray(value);
}

export function isGraphShape(value: unknown): value is Graph {
  if (!object(value) || typeof value.version !== 'number' || typeof value.registryVersion !== 'number' || typeof value.entry !== 'string') return false;
  return Array.isArray(value.nodes) && value.nodes.every((node) => object(node) && typeof node.id === 'string' && typeof node.op === 'string' && typeof node.version === 'number' && object(node.params)) &&
    Array.isArray(value.edges) && value.edges.every((edge) => object(edge) && typeof edge.from === 'string' && typeof edge.to === 'string' && typeof edge.port === 'string') &&
    Array.isArray(value.variables) && value.variables.every((item) => object(item) && typeof item.id === 'string' && typeof item.type === 'string' && typeof item.scope === 'string');
}

export function primitive(registry: Registry, block: Block) {
  return registry.primitives.find((item) => item.id === block.op);
}

export function blockOptions(value: unknown): Option[] {
  return Array.isArray(value)
    ? value.filter((option): option is Option => !!option && typeof option.id === 'string' && typeof option.label === 'string')
    : [];
}

export function portsFor(registry: Registry, block: Block): Port[] {
  const description = primitive(registry, block);
  if (!description) return [];
  const ports = description.ports.filter(({ id }) => {
    const condition = description.conditionalPorts?.find((port) => port.id === id);
    if (!condition) return true;
    const value = block.params[condition.parameter];
    return Object.hasOwn(condition, 'equals') ? value === condition.equals : value !== undefined;
  });
  const dynamic = description.dynamicPorts;
  if (!dynamic || Object.entries(dynamic.when ?? {}).some(([id, values]) => !values.includes(block.params[id] ?? description.parameters.find((parameter) => parameter.id === id)?.default))) return ports;
  return [...ports, ...blockOptions(block.params[dynamic.parameter]).map(({ id, label }) => ({ id: dynamic.prefix + id, label: label || 'Opzione senza testo' }))];
}

export function structureIssue(graph: Graph, registry: Registry): string | undefined {
  if (graph.version !== 1 || graph.registryVersion !== registry.version)
    return 'Questa versione dell’esperienza richiede un editor aggiornato.';
  const blocks = new Map(graph.nodes.map(block => [block.id, block]));
  if (blocks.size !== graph.nodes.length) return 'Due nodi hanno lo stesso identificatore.';
  if (!blocks.size && !graph.entry && !graph.edges.length) return;
  if (!blocks.has(graph.entry)) return 'Scegli un ingresso nella modalità Nodi.';
  const outgoing = new Map<string, Map<string, string>>();
  const incoming = new Set<string>();
  for (const edge of graph.edges) {
    const source = blocks.get(edge.from);
    const target = blocks.get(edge.to);
    if (!source || !target) return 'Un collegamento punta a un nodo assente.';
    if (!portsFor(registry, source).some(p => p.id === edge.port))
      return 'Un collegamento utilizza un’uscita che la configurazione ha disattivato.';
    const exits = outgoing.get(edge.from) ?? new Map<string, string>();
    if (exits.has(edge.port)) return 'Una stessa uscita ha più destinazioni.';
    exits.set(edge.port, edge.to);
    outgoing.set(edge.from, exits);
    if (incoming.has(edge.to) && target.op !== 'sync')
      return 'Più rami entrano in «' + (primitive(registry, target)?.label ?? target.op) + '». In Blocchi i rami possono riunirsi su Riunisci il pubblico.';
    incoming.add(edge.to);
  }
  const done = new Set<string>(), active = new Set<string>();
  const stack = [{ id: graph.entry, leaving: false }];
  while (stack.length) {
    const { id, leaving } = stack.pop()!;
    if (leaving) { active.delete(id); done.add(id); continue; }
    if (active.has(id)) return 'Il percorso contiene un ciclo.';
    if (done.has(id)) continue;
    const block = blocks.get(id)!;
    if (primitive(registry, block)?.version !== block.version) return 'Una versione della primitiva richiede un editor aggiornato.';
    active.add(id);
    stack.push({ id, leaving: true });
    for (const target of outgoing.get(id)?.values() ?? []) stack.push({ id: target, leaving: false });
  }
  if (done.size !== blocks.size) return 'Alcuni nodi sono scollegati dal percorso iniziale.';
}
export function canEditStructure(graph: Graph, registry: Registry) {
  return structureIssue(graph, registry) === undefined;
}

export function newBlock(description: Primitive, id: string = newCommandId()): Block {
  return {
    id,
    op: description.id,
    version: description.version,
    params: Object.fromEntries(description.parameters.flatMap((parameter) => parameter.default === undefined
      ? []
      : [[parameter.id, structuredClone(parameter.default)]])),
  };
}

export function slotTarget(graph: Graph, slot: Slot) {
  return slot ? graph.edges.find((edge) => edge.from === slot.from && edge.port === slot.port)?.to : graph.entry || undefined;
}

export function blockSlot(graph: Graph, id: string): Slot {
  const incoming = graph.edges.find((edge) => edge.to === id);
  return incoming ? { from: incoming.from, port: incoming.port } : null;
}

function replaceSlot(graph: Graph, slot: Slot, id?: string): Graph {
  if (!slot) return { ...graph, entry: id ?? '' };
  const edges = graph.edges.filter((edge) => edge.from !== slot.from || edge.port !== slot.port);
  if (id) edges.push({ ...slot, to: id });
  return { ...graph, edges };
}

function branchIds(graph: Graph, id: string): Set<string> {
  const ids = new Set([id]);
  for (const current of ids) {
    for (const edge of graph.edges) if (edge.from === current) ids.add(edge.to);
  }
  return ids;
}

export function insertBlock(graph: Graph, slot: Slot, block: Block, continuation?: string): Graph {
  const current = slotTarget(graph, slot);
  if (current && !continuation) return graph;
  const updated = replaceSlot(graph, slot, block.id);
  return {
    ...updated,
    nodes: [...updated.nodes, block],
    edges: current && continuation ? [...updated.edges, { from: block.id, port: continuation, to: current }] : updated.edges,
  };
}

export function moveBlock(graph: Graph, id: string, destination: Slot, continuation?: string): Graph {
  if (slotTarget(graph, destination) === id || (destination && (continuation ? destination.from === id : branchIds(graph, id).has(destination.from)))) return graph;
  const previous = blockSlot(graph, id);
  const following = continuation ? slotTarget(graph, { from: id, port: continuation }) : undefined;
  let moved = replaceSlot(graph, previous, following);
  const next = slotTarget(moved, destination);
  if (next && !continuation) return graph;
  moved = replaceSlot(moved, destination, id);
  return continuation ? replaceSlot(moved, { from: id, port: continuation }, next) : moved;
}

export function duplicateBlock(graph: Graph, id: string, destination: Slot, continuation?: string, makeId: (id: string) => string = () => newCommandId()): Graph {
  const original = graph.nodes.find((block) => block.id === id);
  if (!original) return graph;
  const clone = (block: Block) => ({ ...block, id: makeId(block.id), params: JSON.parse(JSON.stringify(block.params)) as Block['params'] });
  if (continuation) return insertBlock(graph, destination, clone(original), continuation);
  if (slotTarget(graph, destination)) return graph;
  const branch = branchIds(graph, id);
  const copies = new Map(graph.nodes.filter((block) => branch.has(block.id)).map((block) => [block.id, clone(block)]));
  const updated = replaceSlot(graph, destination, copies.get(id)!.id);
  return {
    ...updated,
    nodes: [...updated.nodes, ...copies.values()],
    edges: [
      ...updated.edges,
      ...graph.edges.filter((edge) => branch.has(edge.from)).map(({ from, port, to }) => ({ from: copies.get(from)!.id, port, to: copies.get(to)!.id })),
    ],
  };
}

export function removeBlock(graph: Graph, id: string, continuation?: string): Graph {
  const following = continuation ? slotTarget(graph, { from: id, port: continuation }) : undefined;
  const updated = replaceSlot(graph, blockSlot(graph, id), following);
  const reachable = branchIds(updated, updated.entry);
  return { ...updated, nodes: updated.nodes.filter((block) => reachable.has(block.id)), edges: updated.edges.filter((edge) => reachable.has(edge.from)) };
}

export function reorderBlock(graph: Graph, first: string, second: string, firstPort: string, secondPort: string): Graph {
  if (slotTarget(graph, { from: first, port: firstPort }) !== second) return graph;
  const following = slotTarget(graph, { from: second, port: secondPort });
  const updated = replaceSlot(graph, blockSlot(graph, first), second);
  return replaceSlot(replaceSlot(updated, { from: second, port: secondPort }, first), { from: first, port: firstPort }, following);
}

export function connectSync(graph: Graph, registry: Registry, slot: Slot, id: string): Graph {
  if (!slot || slotTarget(graph, slot) || graph.nodes.find((node) => node.id === id)?.op !== 'sync') return graph;
  const candidate = replaceSlot(graph, slot, id);
  return canEditStructure(candidate, registry) ? candidate : graph;
}

export type Comparison = {
  variable: string;
  operator: 'eq' | 'ne' | 'lt' | 'lte' | 'gt' | 'gte' | 'contains' | 'in' | 'exists' | 'missing';
  field?: 'total' | 'outcome';
  value?: unknown;
};
export type Condition = Comparison | { operator: 'and' | 'or'; conditions: Condition[] };

export function choiceOptions(graph: Graph, variable?: string): Option[] {
  if (!variable) return [];
  return [...new Map(graph.nodes.filter(({ params }) => params.variable === variable)
    .flatMap(({ params }) => blockOptions(params.options)).map((item) => [item.id, item])).values()];
}

export function initialValue(type: Variable['type']): Variable['initial'] {
  if (type === 'text') return '';
  if (type === 'boolean') return false;
  if (type === 'integer' || type === 'number') return 0;
  if (type === 'choiceSet' || type === 'choices') return [];
  if (type === 'rollResult') return { total: 0, outcome: 'failure' };
}

export function conditionUses(value: unknown, id: string): boolean {
  const condition = value as Condition | undefined;
  if (!condition || typeof condition !== 'object') return false;
  return 'conditions' in condition ? Array.isArray(condition.conditions) && condition.conditions.some((clause) => conditionUses(clause, id)) : condition.variable === id;
}

export function renameCondition(value: unknown, oldId: string, newId: string): unknown {
  const condition = value as Condition | undefined;
  if (!condition || typeof condition !== 'object') return value;
  if ('conditions' in condition) {
    if (!Array.isArray(condition.conditions)) return condition;
    return { ...condition, conditions: condition.conditions.map((clause) => renameCondition(clause, oldId, newId)) };
  }
  return condition.variable === oldId ? { ...condition, variable: newId } : condition;
}
