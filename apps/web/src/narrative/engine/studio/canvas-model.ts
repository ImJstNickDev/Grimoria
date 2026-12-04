import { abilityLabels, skillLabels } from '../../../builder/labels.ts';
import { newCommandId } from '../../../game/command.ts';
import { portsFor, type Block, type Edge, type Graph, type Registry } from '../graph.ts';

export type CanvasPoint = { x: number; y: number };
export type CanvasRect = CanvasPoint & { width: number; height: number };
export type CanvasViewport = CanvasPoint & { zoom: number };
export type StudioGroup = { id: string; title: string; nodes: string[]; comment?: string };
export type StudioLayout = {
  version: 1;
  positions: Record<string, CanvasPoint>;
  groups: StudioGroup[];
  viewport?: CanvasViewport;
};
export type CanvasTrace = {
  nodes?: Record<string, 'active' | 'waiting' | 'visited' | 'failed'>;
  edges?: Edge[];
};

export const studioNodeMime = 'application/x-grimoria-node';
export const blankLayout = (): StudioLayout => ({ version: 1, positions: {}, groups: [] });

export const canvasGrid = 20;
export const nodeWidth = 232;
export const nodeHeader = 64;
export const portHeight = 32;
export const nodeInset = 12;

export function canvasPorts(registry: Registry, block: Block, outgoing: Edge[]) {
  const available = portsFor(registry, block);
  const attached = new Set(outgoing.map(({ port }) => port));
  const live = new Map(available.map((port) => [port.id, { ...port, obsolete: false, attached: attached.has(port.id) }]));
  for (const id of attached) {
    if (!live.has(id)) live.set(id, { id, label: id, obsolete: true, attached: true });
  }
  return [...live.values()];
}

const comparisonLabels = {
  eq: 'è uguale a', ne: 'è diverso da', lt: 'è minore di', lte: 'è al massimo',
  gt: 'è maggiore di', gte: 'è almeno', contains: 'contiene', in: 'è in',
  exists: 'ha un valore', missing: 'è senza valore',
};

export function canvasNodeDetails(block: Block) {
  const { condition, dc, stat, dcVisibility } = block.params;
  if (block.op === 'roll') {
    const ability = typeof stat === 'string' && Object.hasOwn(abilityLabels, stat) ? abilityLabels[stat as keyof typeof abilityLabels] : '';
    const statistic = skillLabels.find(([id]) => id === stat)?.[2] ?? ability;
    const difficulty = typeof dc === 'number' && Number.isFinite(dc) ? `CD ${dc} ${dcVisibility === 'public' ? 'pubblica' : 'riservata'}` : '';
    return [statistic, difficulty].filter(Boolean).join(' · ');
  }
  if (!condition || typeof condition !== 'object' || !('operator' in condition) || typeof condition.operator !== 'string') return '';
  const { operator } = condition;
  if ('conditions' in condition && Array.isArray(condition.conditions)) {
    return `${operator === 'or' ? 'Almeno una vera' : 'Tutte vere'} · ${condition.conditions.length} condizioni`;
  }
  if (!Object.hasOwn(comparisonLabels, operator)) return '';
  const field = 'field' in condition ? condition.field : undefined;
  const fieldLabel = field === 'total' ? 'Totale fisico' : field === 'outcome' ? 'Esito' : '';
  const formatValue = (value: unknown) => {
    if (typeof value === 'boolean') return value ? 'Sì' : 'No';
    if (field === 'outcome' && value === 'success') return 'Successo';
    if (field === 'outcome' && value === 'failure') return 'Fallimento';
    return typeof value === 'string' || typeof value === 'number' ? String(value) : '';
  };
  const raw = 'value' in condition && operator !== 'exists' && operator !== 'missing' ? condition.value : undefined;
  const value = Array.isArray(raw) ? raw.map(formatValue).filter(Boolean).join(', ') : formatValue(raw);
  return [fieldLabel, comparisonLabels[operator as keyof typeof comparisonLabels], value].filter(Boolean).join(' ');
}

export function nodeHeight(outletCount: number) {
  return nodeHeader + Math.max(outletCount, 1) * portHeight + nodeInset;
}

export function overlaps(a: CanvasRect, b: CanvasRect) {
  return a.x < b.x + b.width && a.x + a.width > b.x && a.y < b.y + b.height && a.y + a.height > b.y;
}

export function boxSelection(selection: CanvasRect, rects: Map<string, CanvasRect>) {
  return [...rects].flatMap(([id, rect]) => overlaps(selection, rect) ? [id] : []);
}

export function bounds(rects: Iterable<CanvasRect>): CanvasRect | undefined {
  let left = Infinity;
  let top = Infinity;
  let right = -Infinity;
  let bottom = -Infinity;
  for (const rect of rects) {
    left = Math.min(left, rect.x);
    top = Math.min(top, rect.y);
    right = Math.max(right, rect.x + rect.width);
    bottom = Math.max(bottom, rect.y + rect.height);
  }
  if (Number.isFinite(left)) return { x: left, y: top, width: right - left, height: bottom - top };
}

export function fitCanvasViewport(width: number, height: number, rect: CanvasRect): CanvasViewport {
  // Canvas controls occupy screen pixels even when the graph is very small.
  const top = 70;
  const bottom = 66;
  const horizontal = 48;
  const zoom = Math.min(1, Math.max(1, width - horizontal) / rect.width, Math.max(1, height - top - bottom) / rect.height);
  return {
    x: width / 2 - (rect.x + rect.width / 2) * zoom,
    y: (height + top - bottom) / 2 - (rect.y + rect.height / 2) * zoom,
    zoom,
  };
}

export function boxBetween(a: CanvasPoint, b: CanvasPoint): CanvasRect {
  return { x: Math.min(a.x, b.x), y: Math.min(a.y, b.y), width: Math.abs(a.x - b.x), height: Math.abs(a.y - b.y) };
}

export function snapPoint(point: CanvasPoint): CanvasPoint {
  return { x: Math.round(point.x / canvasGrid) * canvasGrid, y: Math.round(point.y / canvasGrid) * canvasGrid };
}

export function freeNodePosition(preferred: CanvasPoint, occupied: Iterable<CanvasRect>) {
  const rects = [...occupied];
  const fits = (point: CanvasPoint) => !rects.some((rect) => overlaps({ ...point, width: nodeWidth + 12, height: nodeHeight(2) + 12 }, rect));
  if (fits(preferred)) return preferred;
  const stride = 160;
  for (let distance = 1; distance <= rects.length; distance++) {
    for (const offset of [{ x: 0, y: stride }, { x: 260, y: 0 }, { x: -260, y: 0 }, { x: 0, y: -stride }]) {
      const candidate = { x: preferred.x + offset.x * distance, y: preferred.y + offset.y * distance };
      if (fits(candidate)) return candidate;
    }
  }
  const area = bounds(rects);
  return area ? { x: preferred.x, y: Math.ceil((area.y + area.height + 16) / canvasGrid) * canvasGrid } : preferred;
}

export function layoutGraph(graph: Graph, registry: Registry, positions: StudioLayout['positions']): StudioLayout['positions'] {
  const nodes = new Map(graph.nodes.map((node) => [node.id, node]));
  const outgoing = new Map<string, Edge[]>();
  for (const edge of graph.edges) {
    const edges = outgoing.get(edge.from) ?? [];
    edges.push(edge);
    outgoing.set(edge.from, edges);
  }

  const links = new Map<string, string[]>();
  const heights = new Map<string, number>();
  for (const [id, node] of nodes) {
    const edges = outgoing.get(id) ?? [];
    const ports = canvasPorts(registry, node, edges);
    heights.set(id, nodeHeight(ports.length));
    const targets = new Map(edges.map(({ port, to }) => [port, to]));
    links.set(id, ports.flatMap(({ id, obsolete }) => {
      const target = targets.get(id);
      return !obsolete && target && nodes.has(target) ? [target] : [];
    }));
  }

  const ranks = new Map<string, number>();
  if (nodes.has(graph.entry)) ranks.set(graph.entry, 0);
  for (const [id, rank] of ranks) {
    for (const child of links.get(id) ?? []) if (!ranks.has(child)) ranks.set(child, rank + 1);
  }
  // An acyclic branch that rejoins after a longer route fits after both of its parents.
  const degrees = new Map([...ranks.keys()].map((id) => [id, 0]));
  for (const id of ranks.keys()) {
    for (const child of links.get(id) ?? []) degrees.set(child, (degrees.get(child) ?? 0) + 1);
  }
  const queue = [...degrees].filter(([, degree]) => degree === 0).map(([id]) => id);
  for (let i = 0; i < queue.length; i++) {
    const id = queue[i];
    for (const child of links.get(id) ?? []) {
      const degree = (degrees.get(child) ?? 1) - 1;
      degrees.set(child, degree);
      ranks.set(child, Math.max(ranks.get(child) ?? 0, (ranks.get(id) ?? 0) + 1));
      if (degree === 0) queue.push(child);
    }
  }

  const combined = new Map<string, CanvasPoint>();
  const occupied: CanvasRect[] = [];
  for (const [id, position] of Object.entries(positions)) {
    if (!nodes.has(id) || !Number.isFinite(position.x) || !Number.isFinite(position.y)) continue;
    combined.set(id, position);
    occupied.push({ ...position, width: nodeWidth, height: heights.get(id)! });
  }
  const origin = { x: 0, y: 0 };
  const columns = new Map<number, number>();
  function place(id: string, column: number, startY: number) {
    if (combined.has(id)) return;
    const rect = {
      x: origin.x + column * 320,
      y: Math.max(columns.get(column) ?? startY, startY),
      width: nodeWidth,
      height: heights.get(id)!,
    };
    let conflict = occupied.find((item) => overlaps(rect, item));
    while (conflict) {
      rect.y = Math.ceil((conflict.y + conflict.height + 48) / canvasGrid) * canvasGrid;
      conflict = occupied.find((item) => overlaps(rect, item));
    }
    combined.set(id, { x: rect.x, y: rect.y });
    occupied.push(rect);
    columns.set(column, Math.ceil((rect.y + rect.height + 48) / canvasGrid) * canvasGrid);
  }
  for (const [id, rank] of ranks) place(id, rank, origin.y);

  const reachableRects = [...ranks.keys()].map((id) => ({ ...combined.get(id)!, width: nodeWidth, height: heights.get(id)! }));
  const main = bounds(reachableRects);
  const orphanY = main ? Math.ceil((main.y + main.height + 96) / canvasGrid) * canvasGrid : origin.y;
  let detached = 0;
  for (const id of nodes.keys()) {
    if (!ranks.has(id) && !combined.has(id)) place(id, detached++ % 3, orphanY);
  }
  return Object.fromEntries(combined);
}

export function sameEdge(a: Edge, b: Edge) {
  return a.from === b.from && a.port === b.port && a.to === b.to;
}

export function upstreamNodes(graph: Graph, registry: Registry, source: string, edges = graph.edges) {
  const validPorts = new Map(graph.nodes.map((node) => [node.id, new Set(portsFor(registry, node).map(({ id }) => id))]));
  const parents = new Map<string, string[]>();
  for (const { from, port, to } of edges) {
    if (!validPorts.get(from)?.has(port) || !validPorts.has(to)) continue;
    const incoming = parents.get(to);
    if (incoming) incoming.push(from);
    else parents.set(to, [from]);
  }
  const upstream = new Set([source]);
  for (const id of upstream) {
    for (const parent of parents.get(id) ?? []) upstream.add(parent);
  }
  return upstream;
}

type ConnectionResult = { graph: Graph; status: 'changed' | 'unchanged' | 'occupied' | 'cycle' | 'invalid' };
export function connectNodes(graph: Graph, registry: Registry, edge: Edge, options: { replace?: boolean; repairIndex?: number } = {}): ConnectionResult {
  const source = graph.nodes.find(({ id }) => id === edge.from);
  if (!source || !graph.nodes.some(({ id }) => id === edge.to) || !portsFor(registry, source).some(({ id }) => id === edge.port)) {
    return { graph, status: 'invalid' };
  }

  const { repairIndex, replace } = options;
  if (repairIndex !== undefined && !graph.edges[repairIndex]) return { graph, status: 'invalid' };
  const occupying = graph.edges.flatMap((item, index) => item.from === edge.from && item.port === edge.port && index !== repairIndex ? [index] : []);
  if (repairIndex === undefined && occupying.length === 1 && sameEdge(graph.edges[occupying[0]], edge)) return { graph, status: 'unchanged' };
  if (repairIndex !== undefined && !occupying.length && sameEdge(graph.edges[repairIndex], edge)) return { graph, status: 'unchanged' };

  const replaces = new Set(occupying);
  if (repairIndex !== undefined) replaces.add(repairIndex);
  const remaining = graph.edges.filter((_, index) => !replaces.has(index));
  if (upstreamNodes(graph, registry, edge.from, remaining).has(edge.to)) return { graph, status: 'cycle' };
  if (occupying.length && !replace) return { graph, status: 'occupied' };

  const insertion = repairIndex ?? occupying[0] ?? graph.edges.length;
  const edges = graph.edges.flatMap((current, index) => index === insertion ? [edge] : replaces.has(index) ? [] : [current]);
  if (insertion === graph.edges.length) edges.push(edge);
  return { graph: { ...graph, edges }, status: 'changed' };
}

export function deleteSelection(graph: Graph, layout: StudioLayout, selection: Iterable<string>) {
  const deleted = new Set(selection);
  return {
    graph: {
      ...graph,
      entry: deleted.has(graph.entry) ? '' : graph.entry,
      nodes: graph.nodes.filter(({ id }) => !deleted.has(id)),
      edges: graph.edges.filter(({ from, to }) => !deleted.has(from) && !deleted.has(to)),
    },
    layout: {
      ...layout,
      positions: Object.fromEntries(Object.entries(layout.positions).filter(([id]) => !deleted.has(id))),
      groups: layout.groups.map((group) => ({ ...group, nodes: group.nodes.filter((id) => !deleted.has(id)) })).filter(({ nodes }) => nodes.length),
    },
  };
}

type NodeClipboard = { nodes: Block[]; edges: Edge[]; positions: Record<string, CanvasPoint> };
const copyBlock = (node: Block): Block => ({ ...node, params: JSON.parse(JSON.stringify(node.params)) as Block['params'] });

export function copySelection(graph: Graph, positions: StudioLayout['positions'], selection: Iterable<string>): NodeClipboard {
  const ids = new Set(selection);
  return {
    nodes: graph.nodes.filter(({ id }) => ids.has(id)).map(copyBlock),
    edges: graph.edges.filter(({ from, to }) => ids.has(from) && ids.has(to)).map((edge) => ({ ...edge })),
    positions: Object.fromEntries(Object.entries(positions).filter(([id]) => ids.has(id)).map(([id, point]) => [id, { ...point }])),
  };
}

export function pasteSelection(graph: Graph, layout: StudioLayout, clipboard: NodeClipboard, point: CanvasPoint,
  makeId: (old: string) => string = () => newCommandId()) {
  const ids = new Map(clipboard.nodes.map(({ id }) => [id, makeId(id)]));
  const frame = bounds(Object.values(clipboard.positions).map((position) => ({ ...position, width: 0, height: 0 })));
  const positions = clipboard.nodes.map(({ id }, index) => {
    const original = Object.hasOwn(clipboard.positions, id) ? clipboard.positions[id] : undefined;
    const offset = original && frame ? { x: original.x - frame.x, y: original.y - frame.y } : { x: 0, y: index * 160 };
    return [ids.get(id)!, { x: point.x + offset.x, y: point.y + offset.y }] as const;
  });
  return {
    graph: {
      ...graph,
      nodes: [...graph.nodes, ...clipboard.nodes.map((node) => ({ ...copyBlock(node), id: ids.get(node.id)! }))],
      edges: [...graph.edges, ...clipboard.edges.map(({ from, port, to }) => ({ from: ids.get(from)!, port, to: ids.get(to)! }))],
    },
    layout: { ...layout, positions: { ...layout.positions, ...Object.fromEntries(positions) } },
    selection: [...ids.values()],
  };
}

export function wirePath(from: CanvasPoint, to: CanvasPoint) {
  const spread = Math.max(34, Math.min(210, Math.abs(to.x - from.x) * .52 + Math.abs(to.y - from.y) * .09));
  return `M ${from.x} ${from.y} C ${from.x + spread} ${from.y}, ${to.x - spread} ${to.y}, ${to.x} ${to.y}`;
}
