<script lang="ts">
  import ArrowRight from '@lucide/svelte/icons/arrow-right';
  import CircleHelp from '@lucide/svelte/icons/circle-help';
  import Focus from '@lucide/svelte/icons/focus';
  import Grid2x2 from '@lucide/svelte/icons/grid-2x2';
  import Hand from '@lucide/svelte/icons/hand';
  import MapIcon from '@lucide/svelte/icons/map';
  import Link2 from '@lucide/svelte/icons/link-2';
  import Minus from '@lucide/svelte/icons/minus';
  import Plus from '@lucide/svelte/icons/plus';
  import Scan from '@lucide/svelte/icons/scan';
  import ScanLine from '@lucide/svelte/icons/scan-line';
  import Search from '@lucide/svelte/icons/search';
  import SlidersHorizontal from '@lucide/svelte/icons/sliders-horizontal';
  import Workflow from '@lucide/svelte/icons/workflow';
  import { onMount, tick, untrack } from 'svelte';
  import { newCommandId } from '../../../game/command';
  import { type GraphIssue } from '../engine-api';
  import { type Edge, type Graph, type Registry, primitive } from '../graph';
  import BlockIcon from '../BlockIcon.svelte';
  import CanvasLinks from './CanvasLinks.svelte';
  import CanvasNode from './CanvasNode.svelte';
  import { searchPrimitive } from './catalogue';
  import {
    type CanvasPoint, type CanvasRect, type CanvasTrace, type CanvasViewport, type StudioGroup, type StudioLayout,
    bounds, boxBetween, boxSelection, canvasGrid, canvasPorts, connectNodes, copySelection, deleteSelection, fitCanvasViewport, freeNodePosition, layoutGraph, nodeHeader,
    nodeHeight, nodeWidth, pasteSelection, portHeight, sameEdge, snapPoint, studioNodeMime, upstreamNodes, wirePath,
  } from './canvas-model';
  import './canvas.css';

  let { graph, registry, layout, selected, issues, trace, readonly = false, onselect, onchange, onlayout, onadd }: {
    graph: Graph;
    registry: Registry;
    layout: StudioLayout;
    selected?: string;
    issues: GraphIssue[];
    trace?: CanvasTrace;
    readonly?: boolean;
    onselect: (id: string) => void;
    onchange: (graph: Graph, layout: StudioLayout) => void;
    onlayout: (layout: StudioLayout) => void;
    onadd: (op: string, point: CanvasPoint) => void;
  } = $props();

  type Source = Pick<Edge, 'from' | 'port'>;
  type PointerGesture =
    | { kind: 'pan'; id: number; start: CanvasPoint; view: CanvasViewport }
    | { kind: 'move'; id: number; start: CanvasPoint; node: string; selected: string[]; before: StudioLayout['positions'] }
    | { kind: 'box'; id: number; start: CanvasPoint; keep: string[] }
    | { kind: 'wire'; id: number; start: CanvasPoint; source: Source };
  type Pinch = { midpoint: CanvasPoint; distance: number; view: CanvasViewport };
  type Panel = 'add' | 'selection' | 'links' | 'group' | 'confirm' | 'help';

  const marker = $props.id();
  let stage: HTMLElement;
  let root: HTMLElement;
  let minimap = $state<SVGSVGElement>();
  let width = $state(0);
  let height = $state(0);
  let viewport = $state<CanvasViewport>({ x: 64, y: 120, zoom: 1 });
  let pointer = $state<CanvasPoint | undefined>();
  let selection = $state<string[]>([]);
  let preview = $state<StudioLayout['positions']>({});
  let marquee = $state<CanvasRect>();
  let pendingSource = $state<Source>();
  let pendingTarget = $state<string>();
  let wirePoint = $state<CanvasPoint>();
  let edgeIndex = $state<number>();
  let confirmation = $state<{ edge: Edge; repairIndex?: number; previous: Edge[] }>();
  let panel = $state<Panel>();
  let menuPoint = $state<CanvasPoint>({ x: 12, y: 56 });
  let insertPoint = $state<CanvasPoint>({ x: 0, y: 0 });
  let groupEdit = $state<{ id?: string; title: string; comment: string }>({ title: '', comment: '' });
  let search = $state('');
  let status = $state('');
  let snap = $state(true);
  let hand = $state(false);
  let multi = $state(false);
  let showMinimap = $state(true);
  let space = $state(false);
  let moving = $state(false);
  let draggingItem = $state(false);
  let clipboard = $state<ReturnType<typeof copySelection>>();
  let gesture: PointerGesture | undefined;
  let armed = false;
  let suppressClickUntil = 0;
  let pinch: Pinch | undefined;
  const fingers = new Map<number, CanvasPoint>();
  let wheelTimer: ReturnType<typeof setTimeout>;
  let savedViewport: string | undefined;
  let initialized = false;
  let focusingFrom: HTMLElement | undefined;

  const nodes = $derived(new Map(graph.nodes.map((block) => [block.id, block])));
  const outgoing = $derived.by(() => {
    const byNode = new Map<string, Edge[]>();
    for (const edge of graph.edges) {
      const connected = byNode.get(edge.from) ?? [];
      connected.push(edge);
      byNode.set(edge.from, connected);
    }
    return byNode;
  });
  const ports = $derived(new Map([...nodes].map(([id, block]) => [id, canvasPorts(registry, block, outgoing.get(id) ?? [])])));
  const nodeIssues = $derived(new Map([...nodes.keys()].map((id) => [id, issues.filter((item) => item.nodeId === id).map((item) => item.message)])));
  const basePositions = $derived(layoutGraph(graph, registry, layout.positions));
  const rects = $derived(new Map([...nodes.keys()].map((id) => [id, {
    ...(Object.hasOwn(preview, id) ? preview[id] : basePositions[id]),
    width: nodeWidth, height: nodeHeight(ports.get(id)?.length ?? 0),
  }])));
  const groups = $derived(layout.groups.flatMap((group) => {
    const frame = bounds(group.nodes.flatMap((id) => {
      const rectangle = rects.get(id);
      return rectangle ? [rectangle] : [];
    }));
    return frame ? [{ group, rect: { x: frame.x - 24, y: frame.y - 66, width: frame.width + 48, height: frame.height + 90 } }] : [];
  }));
  const world = $derived(bounds([...rects.values(), ...groups.map(({ rect }) => rect)]));
  const miniWorld = $derived(world ? expand(world, 34) : undefined);
  const edges = $derived.by(() => {
    const traces = new Set((trace?.edges ?? []).map(({ from, port, to }) => JSON.stringify([from, port, to])));
    const duplicates = new Map<string, number>();
    for (const { from, port } of graph.edges) {
      const key = JSON.stringify([from, port]);
      duplicates.set(key, (duplicates.get(key) ?? 0) + 1);
    }
    return graph.edges.map((edge, index) => {
      const from = outlet(edge.from, edge.port);
      const to = inlet(edge.to);
      const obsolete = ports.get(edge.from)?.find(({ id }) => id === edge.port)?.obsolete;
      const duplicate = (duplicates.get(JSON.stringify([edge.from, edge.port])) ?? 0) > 1;
      const reported = issues.some(({ nodeId, port, field }) => nodeId === edge.from && (port === edge.port || field === edge.port));
      const begin = from ?? (to && { x: to.x - 70, y: to.y - 24 });
      const end = to ?? (from && { x: from.x + 70, y: from.y + 24 });
      return {
        index, end, missingSource: !from, path: begin && end ? wirePath(begin, end) : '',
        invalid: !from || !to || !!obsolete || duplicate || reported,
        traced: traces.has(JSON.stringify([edge.from, edge.port, edge.to])),
      };
    });
  });
  const selectedIds = $derived(new Set(selection));
  const invalidEdges = $derived(edges.filter(({ invalid }) => invalid).length);
  const filtered = $derived(registry.primitives.filter((item) => searchPrimitive(item, search,
    registry.categories?.find(({ id }) => id === item.category)?.label)));
  const viewportRect = $derived({ x: -viewport.x / viewport.zoom, y: -viewport.y / viewport.zoom, width: width / viewport.zoom, height: height / viewport.zoom });
  const miniViewport = $derived.by(() => {
    if (!miniWorld) return undefined;
    const inset = Math.min(7, miniWorld.width / 12, miniWorld.height / 12);
    const x = Math.max(miniWorld.x + inset, viewportRect.x);
    const y = Math.max(miniWorld.y + inset, viewportRect.y);
    const right = Math.min(miniWorld.x + miniWorld.width - inset, viewportRect.x + viewportRect.width);
    const bottom = Math.min(miniWorld.y + miniWorld.height - inset, viewportRect.y + viewportRect.height);
    return right > x && bottom > y ? { x, y, width: right - x, height: bottom - y } : undefined;
  });
  const blockedTargets = $derived(pendingSource ? upstreamNodes(graph, registry, pendingSource.from) : undefined);
  const wireOrigin = $derived(pendingSource ? outlet(pendingSource.from, pendingSource.port) : undefined);
  const wireEnd = $derived(pendingTarget ? inlet(pendingTarget) : undefined);

  $effect(() => {
    if (!status || pendingSource || pendingTarget || panel) return;
    const timer = setTimeout(() => { status = ''; }, 4500);
    return () => clearTimeout(timer);
  });

  $effect(() => {
    const requested = selected;
    const known = nodes;
    untrack(() => {
      if (!requested || !known.has(requested)) {
        if (selection.length) selection = [];
      } else if (!selection.includes(requested)) selection = [requested];
      else {
        const surviving = selection.filter((id) => known.has(id));
        if (surviving.length !== selection.length) selection = surviving;
      }
    });
  });

  $effect(() => {
    const view = layout.viewport;
    const available = !!width && !!height;
    if (!available) return;
    untrack(() => {
      const fingerprint = view && [view.x, view.y, view.zoom].join('/');
      if (fingerprint !== savedViewport) {
        savedViewport = fingerprint;
        if (view && Number.isFinite(view.x) && Number.isFinite(view.y) && Number.isFinite(view.zoom) && view.zoom > 0) {
          viewport = { ...view, zoom: clampZoom(view.zoom) };
        }
      }
      if (!initialized) {
        initialized = true;
        if (!view && world) {
          const fitted = fitCanvasViewport(width, height, world);
          if (fitted.zoom >= .93) viewport = fitted;
          else {
            const first = rects.get(graph.entry) ?? rects.values().next().value;
            if (first) {
              const zoom = Math.min(1, width / (first.width + 62));
              viewport = { x: Math.min(64, width * .1) - first.x * zoom, y: Math.min(156, height * .28) - first.y * zoom, zoom };
            }
          }
        }
      }
    });
  });

  onMount(() => {
    stage.addEventListener('wheel', wheel, { passive: false });
    return () => {
      stage.removeEventListener('wheel', wheel);
      clearTimeout(wheelTimer);
    };
  });

  function expand(rect: CanvasRect, inset: number): CanvasRect {
    return { x: rect.x - inset, y: rect.y - inset, width: rect.width + inset * 2, height: rect.height + inset * 2 };
  }
  function clampZoom(value: number) {
    return Math.max(.05, Math.min(2.2, value));
  }
  function local(clientX: number, clientY: number): CanvasPoint {
    const rect = stage.getBoundingClientRect();
    return { x: clientX - rect.left, y: clientY - rect.top };
  }
  function stageCenter(): CanvasPoint {
    return { x: width / 2, y: height / 2 };
  }
  function worldPoint(point: CanvasPoint, view = viewport): CanvasPoint {
    return { x: (point.x - view.x) / view.zoom, y: (point.y - view.y) / view.zoom };
  }
  function inlet(id: string): CanvasPoint | undefined {
    const rect = rects.get(id);
    return rect && { x: rect.x, y: rect.y + nodeHeader + portHeight / 2 };
  }
  function outlet(id: string, port: string): CanvasPoint | undefined {
    const rect = rects.get(id);
    const index = ports.get(id)?.findIndex((item) => item.id === port) ?? -1;
    return rect && index >= 0 ? { x: rect.x + rect.width, y: rect.y + nodeHeader + (index + .5) * portHeight } : undefined;
  }
  function centerOn(point: CanvasPoint, zoom: number): CanvasViewport {
    const center = stageCenter();
    return { x: center.x - point.x * zoom, y: center.y - point.y * zoom, zoom };
  }
  export function fit() {
    clearTimeout(wheelTimer);
    viewport = world ? fitCanvasViewport(width, height, world) : { x: 64, y: 120, zoom: 1 };
  }
  export function centerNode(id: string) {
    const rect = rects.get(id);
    if (!rect) return;
    clearTimeout(wheelTimer);
    viewport = centerOn({ x: rect.x + rect.width / 2, y: rect.y + rect.height / 2 }, Math.max(.82, viewport.zoom));
  }
  export function addPosition(): CanvasPoint {
    return freeNodePosition(placement(stageCenter()), rects.values());
  }
  function placement(at: CanvasPoint) {
    const point = worldPoint(at);
    const suggested = { x: point.x - nodeWidth / 2, y: point.y - nodeHeader / 2 };
    return snap ? snapPoint(suggested) : suggested;
  }
  function zoomAt(value: number, anchor = stageCenter(), view = viewport) {
    const zoom = clampZoom(value);
    const point = worldPoint(anchor, view);
    viewport = { zoom, x: anchor.x - point.x * zoom, y: anchor.y - point.y * zoom };
  }
  function persistView() {
    const view = { ...viewport };
    if (readonly || view.zoom < .05 || Math.abs(view.x) > 1_000_000 || Math.abs(view.y) > 1_000_000 || savedViewport === [view.x, view.y, view.zoom].join('/')) return;
    savedViewport = [view.x, view.y, view.zoom].join('/');
    onlayout({ ...layout, viewport: view });
  }
  function zoomBy(factor: number) {
    zoomAt(viewport.zoom * factor);
    persistView();
  }
  function wheel(event: WheelEvent) {
    if (panel || gesture || pinch) return;
    event.preventDefault();
    const scale = event.deltaMode === 1 ? 18 : event.deltaMode === 2 ? height : 1;
    if (event.ctrlKey || event.metaKey || event.altKey || (!event.deltaX && Math.abs(event.deltaY) >= 70 && event.deltaMode === 0)) {
      zoomAt(viewport.zoom * Math.exp(-event.deltaY * scale * .0016), local(event.clientX, event.clientY));
    } else {
      viewport = { ...viewport, x: viewport.x - (event.shiftKey ? event.deltaY : event.deltaX) * scale, y: viewport.y - (event.shiftKey ? 0 : event.deltaY) * scale };
    }
    clearTimeout(wheelTimer);
    wheelTimer = setTimeout(persistView, 180);
  }

  function select(ids: string[], primary = ids.at(-1)) {
    selection = ids;
    edgeIndex = undefined;
    onselect(primary ?? '');
  }
  function toggleNode(id: string, event: MouseEvent) {
    if (performance.now() < suppressClickUntil) return;
    if (pendingSource) {
      pickTarget(id);
      return;
    }
    if (multi || event.shiftKey || event.ctrlKey || event.metaKey) select(selection.includes(id) ? selection.filter((item) => item !== id) : [...selection, id]);
    else select([id], id);
  }

  function pointerDown(event: PointerEvent) {
    if (event.button !== 0 && event.button !== 1) return;
    if (panel) dismiss(false);
    const point = local(event.clientX, event.clientY);
    pointer = point;
    if (event.pointerType === 'touch') {
      fingers.set(event.pointerId, point);
      if (fingers.size === 2) {
        const [a, b] = fingers.values();
        pinch = { midpoint: midpoint(a, b), distance: Math.max(distance(a, b), 1), view: { ...viewport } };
        gesture = undefined;
        preview = {};
        marquee = undefined;
        moving = false;
        wirePoint = undefined;
        cancelLink();
        for (const id of fingers.keys()) stage.setPointerCapture(id);
        event.preventDefault();
        return;
      }
      if (fingers.size > 2) return;
    }

    const target = event.target as Element;
    const card = target.closest<HTMLElement>('[data-node-id]');
    const id = card?.dataset.nodeId;
    const port = target.closest<HTMLElement>('[data-outlet]')?.dataset.outlet;
    const wire = target.closest<SVGElement>('[data-wire]')?.dataset.wire;
    if (event.button === 1 || hand || space) {
      gesture = { kind: 'pan', id: event.pointerId, start: point, view: { ...viewport } };
      stage.focus({ preventScroll: true });
      event.preventDefault();
    } else if (wire !== undefined) {
      if (!readonly || trace) showLink(Number(wire));
      return;
    } else if (!readonly && id && port !== undefined && ports.get(id)?.some((item) => item.id === port && !item.obsolete)) {
      gesture = { kind: 'wire', id: event.pointerId, start: point, source: { from: id, port } };
    } else if (!readonly && id && target.closest('[data-node-grip]')) {
      const current = selection.includes(id) ? [...selection] : (event.shiftKey || multi) ? [...selection, id] : [id];
      gesture = { kind: 'move', id: event.pointerId, start: point, node: id, selected: current,
        before: Object.fromEntries([...rects].map(([key, { x, y }]) => [key, { x, y }])) };
    } else if (!card && !target.closest('button')) {
      stage.focus({ preventScroll: true });
      gesture = (event.pointerType === 'touch' && !multi) || readonly
        ? { kind: 'pan', id: event.pointerId, start: point, view: { ...viewport } }
        : { kind: 'box', id: event.pointerId, start: point, keep: event.shiftKey || multi ? [...selection] : [] };
    } else {
      return;
    }
    armed = false;
    target.setPointerCapture(event.pointerId);
  }
  function pointerMove(event: PointerEvent) {
    const point = local(event.clientX, event.clientY);
    pointer = point;
    if (fingers.has(event.pointerId)) fingers.set(event.pointerId, point);
    if (pinch && fingers.size >= 2) {
      const [a, b] = fingers.values();
      const center = midpoint(a, b);
      const zoom = clampZoom(pinch.view.zoom * distance(a, b) / pinch.distance);
      const anchor = worldPoint(pinch.midpoint, pinch.view);
      viewport = { x: center.x - anchor.x * zoom, y: center.y - anchor.y * zoom, zoom };
      return;
    }
    const action = gesture;
    if (!action || action.id !== event.pointerId) {
      if (pendingSource || pendingTarget) wirePoint = worldPoint(point);
      return;
    }
    const dx = point.x - action.start.x;
    const dy = point.y - action.start.y;
    if (!armed && Math.hypot(dx, dy) < 4) return;
    const firstMove = !armed;
    armed = true;
    moving = true;
    if (action.kind === 'pan') {
      viewport = { ...action.view, x: action.view.x + dx, y: action.view.y + dy };
    } else if (action.kind === 'box') {
      marquee = boxBetween(action.start, point);
    } else if (action.kind === 'wire') {
      if (firstMove) {
        pendingSource = action.source;
        pendingTarget = undefined;
      }
      wirePoint = worldPoint(point);
    } else {
      if (firstMove) select(action.selected, action.node);
      const original = action.before[action.node];
      const next = { x: original.x + dx / viewport.zoom, y: original.y + dy / viewport.zoom };
      const anchor = snap && !event.altKey ? snapPoint(next) : next;
      preview = Object.fromEntries(action.selected.flatMap((id) => {
        const point = action.before[id];
        return point ? [[id, { x: point.x + anchor.x - original.x, y: point.y + anchor.y - original.y }]] : [];
      }));
    }
  }
  function pointerUp(event: PointerEvent, cancelled = false) {
    fingers.delete(event.pointerId);
    if (pinch) {
      if (fingers.size < 2) {
        if (cancelled) viewport = pinch.view;
        else persistView();
        suppressClickUntil = performance.now() + 180;
        pinch = undefined;
      }
      return;
    }
    const action = gesture;
    if (!action || action.id !== event.pointerId) return;
    gesture = undefined;
    moving = false;
    if (cancelled) {
      if (action.kind === 'pan') viewport = action.view;
      if (action.kind === 'wire' && armed) cancelLink();
      marquee = undefined;
      preview = {};
      armed = false;
      return;
    }
    if (armed) {
      suppressClickUntil = performance.now() + 125;
      if (action.kind === 'pan') persistView();
      else if (action.kind === 'move') {
        const changed = Object.entries(preview).some(([id, point]) => point.x !== action.before[id]?.x || point.y !== action.before[id]?.y);
        if (changed) onlayout({ ...layout, positions: { ...basePositions, ...preview } });
      } else if (action.kind === 'box' && marquee) {
        const box = boxBetween(worldPoint({ x: marquee.x, y: marquee.y }), worldPoint({ x: marquee.x + marquee.width, y: marquee.y + marquee.height }));
        select([...new Set([...action.keep, ...boxSelection(box, rects)])]);
      } else if (action.kind === 'wire') {
        const target = document.elementFromPoint(event.clientX, event.clientY);
        const inletId = target?.closest<HTMLElement>('[data-inlet]')?.dataset.inlet;
        if (inletId) pickTarget(inletId, true);
        else status = 'Scegli una porta d’ingresso per completare il collegamento.';
      }
    } else if (action.kind === 'box' || (action.kind === 'pan' && event.pointerType === 'touch')) {
      if (pendingSource || pendingTarget) cancelLink();
      else if ((action.kind === 'box' && !action.keep.length) || (action.kind === 'pan' && !multi)) select([]);
    }
    armed = false;
    preview = {};
    marquee = undefined;
  }
  function midpoint(a: CanvasPoint, b: CanvasPoint): CanvasPoint {
    return { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 };
  }
  function distance(a: CanvasPoint, b: CanvasPoint) {
    return Math.hypot(a.x - b.x, a.y - b.y);
  }

  function cancelLink() {
    pendingSource = undefined;
    pendingTarget = undefined;
    wirePoint = undefined;
    status = '';
  }
  function pickSource(from: string, port: string) {
    if (readonly || performance.now() < suppressClickUntil) return;
    if (ports.get(from)?.find(({ id }) => id === port)?.obsolete) {
      const index = graph.edges.findIndex((edge) => edge.from === from && edge.port === port);
      if (index >= 0) showLink(index);
      return;
    }
    if (pendingTarget) {
      applyLink({ from, port, to: pendingTarget });
      return;
    }
    if (pendingSource?.from === from && pendingSource.port === port) {
      cancelLink();
      return;
    }
    edgeIndex = undefined;
    pendingSource = { from, port };
    wirePoint = undefined;
    status = 'Scegli una porta d’ingresso.';
  }
  function pickTarget(id: string, dragged = false) {
    if (readonly || (!dragged && performance.now() < suppressClickUntil)) return;
    if (pendingSource) {
      applyLink({ ...pendingSource, to: id });
      return;
    }
    if (pendingTarget === id) {
      cancelLink();
      return;
    }
    edgeIndex = undefined;
    pendingTarget = id;
    wirePoint = undefined;
    status = 'Scegli una porta d’uscita.';
  }
  function applyLink(edge: Edge, repairIndex?: number, replace = false) {
    if (readonly) return;
    const result = connectNodes(graph, registry, edge, { repairIndex, replace });
    if (result.status === 'occupied') {
      const previous = graph.edges.filter((item) => item.from === edge.from && item.port === edge.port).map((item) => ({ ...item }));
      confirmation = { edge, repairIndex, previous };
      show('confirm');
    } else if (result.status === 'changed' || result.status === 'unchanged') {
      cancelLink();
      if (result.status === 'changed') onchange(result.graph, layout);
      status = result.status === 'changed' ? 'Collegamento aggiornato.' : 'Collegamento già presente.';
      if (panel === 'confirm' || panel === 'links') dismiss();
      confirmation = undefined;
    } else {
      status = result.status === 'cycle' ? 'Il collegamento creerebbe un ciclo.' : 'Scegli due nodi e un’uscita attiva.';
    }
  }
  function confirmLink() {
    if (!confirmation) return;
    const { edge, repairIndex, previous } = confirmation;
    const current = graph.edges.filter((item) => item.from === edge.from && item.port === edge.port);
    if (previous.length !== current.length || previous.some((item, index) => !sameEdge(item, current[index]))) {
      confirmation = undefined;
      dismiss();
      cancelLink();
      status = 'L’uscita è cambiata. Scegli di nuovo il collegamento.';
      return;
    }
    applyLink(edge, repairIndex, true);
    if (panel === 'confirm') {
      confirmation = undefined;
      dismiss();
    }
  }
  function showLink(index?: number) {
    cancelLink();
    edgeIndex = index;
    show('links');
  }
  function removeEdge(index: number) {
    if (readonly || !graph.edges[index]) return;
    onchange({ ...graph, edges: graph.edges.filter((_, position) => position !== index) }, layout);
    edgeIndex = undefined;
    dismiss();
    status = 'Collegamento rimosso.';
  }

  function show(next: Panel, at?: CanvasPoint) {
    if (!panel && document.activeElement instanceof HTMLElement) focusingFrom = document.activeElement;
    panel = next;
    if (at) menuPoint = { x: Math.max(12, Math.min(at.x, width - 300)), y: Math.max(50, Math.min(at.y, height - 250)) };
    else menuPoint = { x: 12, y: 54 };
    void tick().then(() => root.querySelector<HTMLElement>('.canvas-popover [data-initial-focus], .canvas-popover [data-search]')?.focus());
  }
  function dismiss(restore = true) {
    panel = undefined;
    if (restore) {
      if (focusingFrom?.isConnected && focusingFrom !== document.body) focusingFrom.focus({ preventScroll: true });
      else stage.focus({ preventScroll: true });
    }
    focusingFrom = undefined;
  }
  function showAdd(at?: CanvasPoint) {
    if (readonly) return;
    cancelLink();
    insertPoint = at ? placement(at) : addPosition();
    search = '';
    show('add', at);
  }
  function add(op: string) {
    if (readonly || !registry.primitives.some(({ id }) => id === op)) return;
    dismiss();
    onadd(op, insertPoint);
  }
  function context(event: MouseEvent) {
    if (readonly) return;
    event.preventDefault();
    const target = event.target as Element;
    const at = event.clientX || event.clientY ? local(event.clientX, event.clientY) : stageCenter();
    const id = target.closest<HTMLElement>('[data-node-id]')?.dataset.nodeId;
    const wire = target.closest<SVGElement>('[data-wire]')?.dataset.wire;
    if (wire !== undefined) showLink(Number(wire));
    else if (id) {
      if (!selection.includes(id)) select([id], id);
      insertPoint = placement(at);
      show('selection', at);
    } else showAdd(at);
  }
  function onDragOver(event: DragEvent) {
    if (readonly || !event.dataTransfer?.types.includes(studioNodeMime)) return;
    event.preventDefault();
    event.dataTransfer.dropEffect = 'copy';
    draggingItem = true;
  }
  function onDrop(event: DragEvent) {
    draggingItem = false;
    const op = event.dataTransfer?.getData(studioNodeMime);
    if (readonly || !op || !registry.primitives.some(({ id }) => id === op)) return;
    event.preventDefault();
    onadd(op, placement(local(event.clientX, event.clientY)));
    stage.focus({ preventScroll: true });
  }
  function focusIn(event: FocusEvent) {
    if (!(event.target instanceof HTMLElement) || event.target === stage) return;
    const id = event.target.closest<HTMLElement>('[data-node-id]')?.dataset.nodeId;
    const rect = id ? rects.get(id) : undefined;
    if (rect && id && !moving) {
      const left = rect.x * viewport.zoom + viewport.x;
      const top = rect.y * viewport.zoom + viewport.y;
      if (left + rect.width * viewport.zoom < 0 || top + rect.height * viewport.zoom < 0 || left > width || top > height) centerNode(id);
    }
  }

  function deleteNodes() {
    if (readonly || !selection.length) return;
    const count = selection.length;
    if (count > 1 && (count === nodes.size || count >= 5) &&
        !window.confirm(`Eliminare ${count} nodi e i collegamenti associati?`)) return;
    const result = deleteSelection(graph, layout, selection);
    onchange(result.graph, result.layout);
    select([]);
    if (panel) dismiss();
    status = count === 1 ? 'Nodo rimosso.' : `${count} nodi rimossi.`;
  }
  function copyNodes() {
    if (readonly || !selection.length) return;
    clipboard = copySelection(graph, basePositions, selection);
    status = clipboard.nodes.length === 1 ? 'Nodo copiato.' : `${clipboard.nodes.length} nodi copiati.`;
  }
  function pasteNodes(batch = clipboard, at?: CanvasPoint) {
    if (readonly || !batch?.nodes.length) return;
    const frame = bounds(selection.flatMap((id) => {
      const rect = rects.get(id);
      return rect ? [rect] : [];
    }));
    const point = at ?? (frame ? { x: frame.x + 40, y: frame.y + 40 } : addPosition());
    const result = pasteSelection(graph, layout, batch, snap ? snapPoint(point) : point);
    onchange(result.graph, result.layout);
    select(result.selection);
    if (panel) dismiss();
    status = result.selection.length === 1 ? 'Nodo incollato.' : `${result.selection.length} nodi incollati.`;
  }
  function duplicateNodes() {
    if (selection.length) pasteNodes(copySelection(graph, basePositions, selection));
  }
  function setEntry() {
    if (readonly || selection.length !== 1 || graph.entry === selection[0]) return;
    onchange({ ...graph, entry: selection[0] }, layout);
    dismiss();
    status = 'Nodo iniziale aggiornato.';
  }
  function autoLayout() {
    if (readonly || !nodes.size) return;
    const positions = layoutGraph(graph, registry, {});
    const changed = Object.entries(positions).some(([id, point]) => point.x !== basePositions[id]?.x || point.y !== basePositions[id]?.y);
    if (changed) onlayout({ ...layout, positions });
    void tick().then(fit);
    status = changed ? 'Disposizione aggiornata.' : 'I nodi seguono già la disposizione automatica.';
  }
  function arrange(axis: 'x' | 'y', distribute = false) {
    if (readonly || selection.length < (distribute ? 3 : 2)) return;
    const measure = axis === 'x' ? 'width' : 'height';
    const items = selection.flatMap((id) => {
      const rect = rects.get(id);
      return rect ? [{ id, rect }] : [];
    }).sort((a, b) => a.rect[axis] - b.rect[axis]);
    if (items.length < (distribute ? 3 : 2)) return;
    const start = items[0].rect[axis];
    const end = Math.max(...items.map(({ rect }) => rect[axis] + rect[measure]));
    const span = items.reduce((total, { rect }) => total + rect[measure], 0);
    const step = Math.max(24, (end - start - span) / (items.length - 1));
    let offset = start;
    const positions = Object.fromEntries(items.map(({ id, rect }) => {
      const point = { x: rect.x, y: rect.y, [axis]: offset };
      if (distribute) offset += rect[measure] + step;
      return [id, point];
    }));
    if (items.some(({ id, rect }) => positions[id][axis] !== rect[axis])) {
      onlayout({ ...layout, positions: { ...layout.positions, ...positions } });
      status = distribute ? 'Nodi distribuiti.' : 'Nodi allineati.';
    }
    dismiss();
  }
  function editGroup(group?: StudioGroup) {
    if (readonly || (!group && !selection.length)) return;
    if (!group && layout.groups.length >= 60) {
      status = 'Hai raggiunto il limite di 60 gruppi.';
      return;
    }
    groupEdit = { id: group?.id, title: group?.title ?? '', comment: group?.comment ?? '' };
    show('group');
  }
  function saveGroup(event: SubmitEvent) {
    event.preventDefault();
    const title = groupEdit.title.trim();
    const comment = groupEdit.comment.trim() || undefined;
    if (readonly || !title) return;
    const existing = layout.groups.find(({ id }) => id === groupEdit.id);
    if (!existing && !selection.length) return;
    const group = { id: existing?.id ?? newCommandId(), nodes: existing?.nodes ?? [...selection], title, comment };
    const result = existing ? layout.groups.map((item) => item.id === existing.id ? group : item) :
      [...layout.groups.map((item) => ({ ...item, nodes: item.nodes.filter((id) => !selection.includes(id)) })).filter(({ nodes }) => nodes.length), group];
    onlayout({ ...layout, groups: result });
    dismiss();
    status = 'Gruppo salvato.';
  }
  function removeGroup() {
    if (readonly || !groupEdit.id) return;
    onlayout({ ...layout, groups: layout.groups.filter(({ id }) => id !== groupEdit.id) });
    dismiss();
    status = 'Gruppo rimosso.';
  }
  function moveMinimap(event: MouseEvent) {
    const matrix = minimap?.getScreenCTM();
    if (!matrix) return;
    const point = new DOMPoint(event.clientX, event.clientY).matrixTransform(matrix.inverse());
    viewport = centerOn(point, viewport.zoom);
    persistView();
  }

  function keyDown(event: KeyboardEvent) {
    const target = event.target;
    if (!(target instanceof Element) || !root.contains(target)) return;
    if (event.key === 'Escape') {
      if (panel) {
        const cancel = panel === 'confirm';
        dismiss();
        if (cancel) cancelLink();
      } else if (pendingSource || pendingTarget) cancelLink();
      else if (selection.length) select([]);
      else return;
      event.stopPropagation();
      event.preventDefault();
      return;
    }
    if (target.closest('input, textarea, select, [contenteditable]') || panel) return;
    if (!event.metaKey && !event.ctrlKey && !event.altKey && event.code === 'Space' && target === stage) {
      space = true;
      event.preventDefault();
      return;
    }
    const key = event.key.toLowerCase();
    const mod = event.metaKey || event.ctrlKey;
    if (mod && !readonly) {
      if (key === 'a') select([...nodes.keys()]);
      else if (key === 'c' && selection.length) copyNodes();
      else if (key === 'v' && clipboard) pasteNodes();
      else if (key === 'd' && selection.length) duplicateNodes();
      else return;
    } else if (mod || event.altKey) return;
    else if ((key === 'delete' || key === 'backspace') && !readonly && selection.length) deleteNodes();
    else if (key === 'n' && !readonly) showAdd(pointer);
    else if (key === 'f') fit();
    else if (key === 'c' && (selected || selection.length)) centerNode(selected || selection.at(-1)!);
    else if (key === '+' || key === '=') zoomBy(1.2);
    else if (key === '-') zoomBy(1 / 1.2);
    else if (key === '0') { zoomAt(1); persistView(); }
    else if (target === stage && ['arrowup', 'arrowdown', 'arrowleft', 'arrowright'].includes(key)) {
      const x = key === 'arrowleft' ? 45 : key === 'arrowright' ? -45 : 0;
      const y = key === 'arrowup' ? 45 : key === 'arrowdown' ? -45 : 0;
      viewport = { ...viewport, x: viewport.x + x, y: viewport.y + y };
      persistView();
    } else return;
    event.preventDefault();
    event.stopPropagation();
  }
</script>

<svelte:window onkeydown={keyDown} onkeyup={(event) => { if (event.code === 'Space') space = false; }} onblur={() => { space = false; }} />

<section class="studio-node-canvas" class:canvas-drag-over={draggingItem} bind:this={root} aria-label="Editor del grafo">
  <!-- svelte-ignore a11y_no_noninteractive_tabindex (the keyboard viewport is the focus anchor for navigation keys) -->
  <div class="canvas-stage" class:canvas-hand={hand || space} class:canvas-moving={moving} class:canvas-readonly={readonly} bind:this={stage} bind:clientWidth={width} bind:clientHeight={height}
    tabindex="0" role="application" aria-label="Area dei nodi" aria-describedby={marker + '-instructions'}
    style:--canvas-grid={Math.max(canvasGrid * viewport.zoom, 9) + 'px'} style:--canvas-grid-x={viewport.x % Math.max(canvasGrid * viewport.zoom, 9) + 'px'} style:--canvas-grid-y={viewport.y % Math.max(canvasGrid * viewport.zoom, 9) + 'px'}
    onpointerdown={pointerDown} onpointermove={pointerMove} onpointerup={(event) => pointerUp(event)} onpointercancel={(event) => pointerUp(event, true)}
    oncontextmenu={context} onfocusin={focusIn} ondragover={onDragOver} ondrop={onDrop} ondragleave={(event) => {
      if (!(event.relatedTarget instanceof Node) || !stage.contains(event.relatedTarget)) draggingItem = false;
    }}
    ondblclick={(event) => {
      if (!(event.target as Element).closest('[data-node-id], [data-wire], button')) showAdd(local(event.clientX, event.clientY));
    }}>
    <p class="canvas-sr-only" id={marker + '-instructions'}>Usa Tab per raggiungere nodi e porte. {#if !readonly}Premi N per cercare un nodo. {/if}Premi F per inquadrare il grafo e C per centrare la selezione. I comandi del canvas includono i collegamenti e la guida.</p>

    <div class="canvas-world canvas-groups" style:transform={`translate(${viewport.x}px, ${viewport.y}px) scale(${viewport.zoom})`}>
      {#each groups as {group, rect} (group.id)}
        <div class="canvas-group" style:left={rect.x + 'px'} style:top={rect.y + 'px'} style:width={rect.width + 'px'} style:height={rect.height + 'px'}>
          {#if readonly}<strong>{group.title}</strong>
          {:else}<button type="button" class="canvas-group-label" title="Modifica gruppo" onclick={() => editGroup(group)}><ScanLine size={15} aria-hidden="true" /><strong>{group.title}</strong></button>{/if}
          {#if group.comment}<p title={group.comment}>{group.comment}</p>{/if}
        </div>
      {/each}
    </div>

    <svg class="canvas-wires" width="100%" height="100%" aria-hidden="true">
      <defs>
        <marker id={marker + '-arrow'} viewBox="0 0 8 8" refX="7" refY="4" markerWidth="6" markerHeight="6" orient="auto" markerUnits="strokeWidth">
          <path d="M 1 1 L 7 4 L 1 7" class="canvas-wire-arrow" />
        </marker>
      </defs>
      <g transform={`translate(${viewport.x} ${viewport.y}) scale(${viewport.zoom})`}>
        {#each edges as edge (edge.index)}
          {#if edge.path}
            <g class="canvas-wire" class:canvas-wire-invalid={edge.invalid} class:canvas-wire-traced={edge.traced} class:canvas-wire-selected={edgeIndex === edge.index}>
              <path class="canvas-wire-visible" d={edge.path} marker-end={`url(#${marker}-arrow)`} />
              <path class="canvas-wire-hit" d={edge.path} data-wire={edge.index} />
              {#if edge.end && !edge.missingSource && edge.invalid && !nodes.has(graph.edges[edge.index].to)}
                <circle class="canvas-wire-ghost" cx={edge.end.x} cy={edge.end.y} r="5" data-wire={edge.index} />
              {/if}
            </g>
          {/if}
        {/each}
        {#if wireOrigin && wirePoint}<path class="canvas-wire-preview" d={wirePath(wireOrigin, wirePoint)} />
        {:else if wirePoint && wireEnd}<path class="canvas-wire-preview" d={wirePath(wirePoint, wireEnd)} />{/if}
      </g>
    </svg>

    <div class="canvas-world canvas-nodes" style:transform={`translate(${viewport.x}px, ${viewport.y}px) scale(${viewport.zoom})`}>
      {#each nodes.values() as block (block.id)}
        <CanvasNode {block} definition={primitive(registry, block)} rectangle={rects.get(block.id)!} ports={ports.get(block.id) ?? []}
          entry={graph.entry === block.id} selected={selectedIds.has(block.id)} {readonly}
          linkTarget={blockedTargets ? (blockedTargets.has(block.id) ? 'cycle' : 'available') : undefined} pending={pendingSource?.from === block.id ? pendingSource.port : undefined}
          problems={nodeIssues.get(block.id) ?? []} trace={trace?.nodes && Object.hasOwn(trace.nodes, block.id) ? trace.nodes[block.id] : undefined}
          onselect={(event) => toggleNode(block.id, event)} oninput={() => pickTarget(block.id)} onoutput={(port) => pickSource(block.id, port)} />
      {/each}
    </div>

    {#if marquee}<div aria-hidden="true" class="canvas-marquee" style:left={marquee.x + 'px'} style:top={marquee.y + 'px'}
      style:width={marquee.width + 'px'} style:height={marquee.height + 'px'}></div>{/if}
  </div>

  <div class="canvas-toolbar" role="group" aria-label="Strumenti del canvas">
    {#if !readonly}
      <button type="button" class="canvas-tool canvas-add" aria-label="Aggiungi nodo" title="Aggiungi nodo (N)" onclick={() => panel === 'add' ? dismiss() : showAdd()}>
        <Plus size={17} aria-hidden="true" /><span>Nodo</span>
      </button>
    {/if}
    <button type="button" class="canvas-tool" aria-label="Strumento mano" aria-pressed={hand} title="Sposta la vista trascinando"
      onclick={() => { hand = !hand; if (hand) cancelLink(); }}><Hand size={17} aria-hidden="true" /></button>
    {#if !readonly}
      <button type="button" class="canvas-tool" aria-label="Aggancia alla griglia" aria-pressed={snap} title="Aggancia alla griglia"
        onclick={() => { snap = !snap; }}><Grid2x2 size={16} aria-hidden="true" /></button>
      <button type="button" class="canvas-tool" aria-label="Comandi della selezione" title="Comandi della selezione" aria-expanded={panel === 'selection'}
        class:canvas-tool-active={multi} onclick={() => { insertPoint = addPosition(); if (panel === 'selection') dismiss(); else show('selection'); }}>
        <SlidersHorizontal size={17} aria-hidden="true" />
      </button>
    {/if}
    <button type="button" class="canvas-tool" class:canvas-links-invalid={invalidEdges > 0}
      aria-label={invalidEdges ? `Collegamenti · ${invalidEdges} da riparare` : 'Collegamenti'} title={invalidEdges ? `${invalidEdges} collegamenti da riparare` : 'Collegamenti'}
      onclick={() => panel === 'links' ? dismiss() : showLink()}><Link2 size={17} aria-hidden="true" />{#if invalidEdges}<span>{invalidEdges}</span>{/if}</button>
    {#if !readonly}
      <button type="button" class="canvas-tool canvas-auto" aria-label="Disponi automaticamente" title="Disponi automaticamente"
        disabled={!nodes.size} onclick={autoLayout}><Workflow size={17} aria-hidden="true" /></button>
    {/if}
  </div>

  {#if !nodes.size}
    <div class="canvas-empty">
      <Workflow size={31} strokeWidth={1.4} aria-hidden="true" />
      <strong>Il grafo è vuoto</strong>
      {#if !readonly}<button type="button" class="shell-button" onclick={() => showAdd()}>Aggiungi il primo nodo</button>{/if}
    </div>
  {/if}

  {#if miniWorld && showMinimap}
    <button type="button" class="canvas-minimap" aria-label="Mappa del grafo · inquadra tutto" title="Mappa del grafo · seleziona un punto o inquadra tutto"
      onclick={(event) => { if (event.detail === 0) fit(); else moveMinimap(event); }}>
      <svg aria-hidden="true" bind:this={minimap} viewBox={`${miniWorld.x} ${miniWorld.y} ${miniWorld.width} ${miniWorld.height}`}>
        {#each edges as edge (edge.index)}
          {#if edge.path}<path class="canvas-mini-wire" class:canvas-mini-invalid={edge.invalid} d={edge.path} vector-effect="non-scaling-stroke" />{/if}
        {/each}
        {#each rects.entries() as [id, rect] (id)}
          <rect class="canvas-mini-node" class:canvas-mini-selected={selectedIds.has(id)} class:canvas-mini-entry={id === graph.entry}
            x={rect.x} y={rect.y} width={rect.width} height={rect.height} rx="10" />
        {/each}
        {#if miniViewport}
          <rect class="canvas-mini-view" x={miniViewport.x} y={miniViewport.y} width={miniViewport.width} height={miniViewport.height}
            vector-effect="non-scaling-stroke" />
        {/if}
      </svg>
    </button>
  {/if}

  <div class="canvas-footer">
    <div class="canvas-view-controls" role="group" aria-label="Vista del canvas">
      <button type="button" class="canvas-tool" aria-label="Zoom indietro" title="Zoom indietro (−)" onclick={() => zoomBy(1 / 1.2)}><Minus size={16} aria-hidden="true" /></button>
      <button type="button" class="canvas-tool canvas-zoom-value" aria-label={`Zoom ${Math.round(viewport.zoom * 100)}%, ripristina al 100%`} title="Ripristina zoom (0)"
        onclick={() => { zoomAt(1); persistView(); }}>{Math.round(viewport.zoom * 100)}%</button>
      <button type="button" class="canvas-tool" aria-label="Zoom avanti" title="Zoom avanti (+)" onclick={() => zoomBy(1.2)}><Plus size={16} aria-hidden="true" /></button>
      <button type="button" class="canvas-tool" aria-label="Inquadra tutto" title="Inquadra tutto (F)" disabled={!nodes.size} onclick={fit}><Scan size={17} aria-hidden="true" /></button>
      <button type="button" class="canvas-tool" aria-label="Centra selezione" title="Centra selezione (C)" disabled={!selection.length}
        onclick={() => { const id = selected || selection.at(-1); if (id) centerNode(id); }}><Focus size={17} aria-hidden="true" /></button>
      {#if miniWorld}
        <button type="button" class="canvas-tool canvas-map-toggle" aria-label="Minimappa" aria-pressed={showMinimap}
          title={showMinimap ? 'Nascondi minimappa' : 'Mostra minimappa'} onclick={() => { showMinimap = !showMinimap; }}><MapIcon size={16} aria-hidden="true" /></button>
      {/if}
    </div>
    <div class="canvas-footer-status">
      {#if selection.length > 1}<span>{selection.length} selezionati</span>{/if}
      <span>{nodes.size} {nodes.size === 1 ? 'nodo' : 'nodi'} · {graph.edges.length} {graph.edges.length === 1 ? 'collegamento' : 'collegamenti'}</span>
    </div>
    <button type="button" class="canvas-tool canvas-help" aria-label="Guida del canvas" title="Guida del canvas" onclick={() => panel === 'help' ? dismiss() : show('help')}>
      <CircleHelp size={17} aria-hidden="true" />
    </button>
  </div>
  <p class="canvas-sr-only" role="status">{status}</p>
  <div class="canvas-feedback" class:canvas-feedback-visible={!!status}>
    {#if status}<span aria-hidden="true">{status}</span>{/if}
    {#if pendingSource || pendingTarget}<button class="canvas-close" aria-label="Annulla collegamento" title="Annulla collegamento" type="button" onclick={cancelLink}>×</button>{/if}
  </div>

  {#if panel === 'add'}
    <div class="canvas-popover canvas-search-panel" role="dialog" aria-label="Aggiungi nodo" style:left={menuPoint.x + 'px'} style:top={menuPoint.y + 'px'} style:max-height={Math.max(120, height - menuPoint.y - 12) + 'px'}>
      <div class="canvas-popover-heading">
        <strong>Aggiungi nodo</strong><button class="canvas-close" aria-label="Chiudi ricerca" type="button" onclick={() => dismiss()}>×</button>
      </div>
      <div class="canvas-search">
        <Search size={16} aria-hidden="true" />
        <input bind:value={search} placeholder="Cerca nel registro…" aria-label="Cerca nel registro" data-search onkeydown={(event) => {
          if (event.key === 'Enter' && filtered[0]) { event.preventDefault(); add(filtered[0].id); }
          if (event.key === 'ArrowDown') { event.preventDefault(); root.querySelector<HTMLElement>('.canvas-search-list button')?.focus(); }
        }} />
      </div>
      <div class="canvas-search-list">
        {#each filtered as item (item.id)}
          <button type="button" onclick={() => add(item.id)}>
            <span class="canvas-search-icon"><BlockIcon op={item.id} size={17} /></span>
            <span><strong>{item.label}</strong><small>{registry.categories?.find(({ id }) => id === item.category)?.label}</small></span>
            <ArrowRight size={14} aria-hidden="true" />
          </button>
        {:else}<p>Nessun nodo corrispondente.</p>{/each}
      </div>
    </div>
  {:else if panel === 'selection'}
    <div class="canvas-popover canvas-selection-panel" role="dialog" aria-label="Comandi della selezione" style:left={menuPoint.x + 'px'} style:top={menuPoint.y + 'px'} style:max-height={Math.max(120, height - menuPoint.y - 12) + 'px'}>
      <div class="canvas-popover-heading">
        <strong>{selection.length > 1 ? `${selection.length} nodi selezionati` : 'Selezione'}</strong>
        <button class="canvas-close" aria-label="Chiudi comandi della selezione" type="button" onclick={() => dismiss()}>×</button>
      </div>
      <div class="canvas-selection-list">
        <button type="button" data-initial-focus aria-pressed={multi} onclick={() => { multi = !multi; dismiss(); }}>
          {multi ? 'Termina selezione multipla' : 'Selezione multipla'}
        </button>
        {#if selection.length === 1 && graph.entry !== selection[0]}
          <button type="button" data-initial-focus onclick={setEntry}>Imposta come inizio</button>
        {/if}
        {#if selection.length}
          <button type="button" data-initial-focus onclick={() => editGroup()}>Raggruppa</button>
          <button type="button" onclick={() => { copyNodes(); dismiss(); }}>Copia <kbd>Ctrl+C</kbd></button>
          <button type="button" onclick={duplicateNodes}>Duplica <kbd>Ctrl+D</kbd></button>
          <button type="button" class="canvas-danger" onclick={deleteNodes}>Elimina {selection.length === 1 ? 'nodo' : 'nodi'} <kbd>Canc</kbd></button>
        {/if}
        {#if clipboard}<button type="button" data-initial-focus onclick={() => pasteNodes(clipboard, insertPoint)}>Incolla <kbd>Ctrl+V</kbd></button>{/if}
        {#if selection.length > 1}
          <div class="canvas-selection-divider"></div>
          <button type="button" onclick={() => arrange('x')}>Allinea a sinistra</button>
          <button type="button" onclick={() => arrange('y')}>Allinea in alto</button>
        {/if}
        {#if selection.length > 2}
          <button type="button" onclick={() => arrange('x', true)}>Distribuisci orizzontalmente</button>
          <button type="button" onclick={() => arrange('y', true)}>Distribuisci verticalmente</button>
        {/if}
      </div>
    </div>
  {:else if panel === 'links'}
    <CanvasLinks {graph} {registry} index={edgeIndex} {readonly} bad={(index) => edges[index]?.invalid ?? false}
      onselect={(index) => { edgeIndex = index; }} onrepair={(index, edge) => applyLink(edge, index)} onremove={removeEdge}
      onclose={() => { edgeIndex = undefined; dismiss(); }} />
  {:else if panel === 'confirm'}
    <div class="canvas-popover canvas-link-panel" role="dialog" aria-label="Sostituisci collegamento">
      <div class="canvas-popover-heading">
        <strong>Sostituisci collegamento</strong><button class="canvas-close" aria-label="Chiudi conferma" type="button" onclick={() => { dismiss(); cancelLink(); }}>×</button>
      </div>
      <p>Questa uscita è già collegata. Sostituire il collegamento esistente?</p>
      <div class="canvas-popover-actions">
        <button type="button" class="shell-button" data-initial-focus onclick={() => { dismiss(); cancelLink(); }}>Annulla</button>
        <button type="button" class="shell-button shell-primary" onclick={confirmLink}>Sostituisci</button>
      </div>
    </div>
  {:else if panel === 'group'}
    <div class="canvas-popover canvas-link-panel" role="dialog" aria-label={groupEdit.id ? 'Modifica gruppo' : 'Nuovo gruppo'}>
      <div class="canvas-popover-heading">
        <strong>{groupEdit.id ? 'Modifica gruppo' : 'Nuovo gruppo'}</strong><button class="canvas-close" aria-label="Chiudi gruppo" type="button" onclick={() => dismiss()}>×</button>
      </div>
      <form class="canvas-link-form" onsubmit={saveGroup}>
        <label class="canvas-field"><span>Titolo</span><input bind:value={groupEdit.title} maxlength="160" required data-initial-focus /></label>
        <label class="canvas-field"><span>Commento</span><textarea bind:value={groupEdit.comment} maxlength="2000" rows="3"></textarea></label>
        <div class="canvas-popover-actions">
          {#if groupEdit.id}<button type="button" class="shell-button canvas-danger" onclick={removeGroup}>Rimuovi gruppo</button>{/if}
          <button type="submit" class="shell-button shell-primary" disabled={!groupEdit.title.trim()}>Salva gruppo</button>
        </div>
      </form>
    </div>
  {:else if panel === 'help'}
    <div class="canvas-popover canvas-help-panel" role="dialog" aria-label="Guida del canvas">
      <div class="canvas-popover-heading">
        <strong>Guida del canvas</strong><button class="canvas-close" aria-label="Chiudi guida" type="button" data-initial-focus onclick={() => dismiss()}>×</button>
      </div>
      <dl>
        {#if !readonly}
          <div><dt>Aggiungi nodo</dt><dd><kbd>N</kbd></dd></div>
          <div><dt>Collega i nodi</dt><dd>Scegli o trascina l’uscita, poi indica l’ingresso.</dd></div>
          <div><dt>Seleziona più nodi</dt><dd><kbd>Maiusc</kbd> + clic, trascina un riquadro o attiva Selezione multipla.</dd></div>
          <div><dt>Copia, incolla, duplica</dt><dd><kbd>Ctrl</kbd> / <kbd>⌘</kbd> + <kbd>C</kbd>, <kbd>V</kbd>, <kbd>D</kbd></dd></div>
          <div><dt>Elimina la selezione</dt><dd><kbd>Canc</kbd></dd></div>
        {/if}
        <div><dt>Sposta la vista</dt><dd>Mano, tasto centrale, frecce o trascinamento a un dito.</dd></div>
        <div><dt>Inquadra o centra</dt><dd><kbd>F</kbd> / <kbd>C</kbd></dd></div>
        <div><dt>Zoom</dt><dd><kbd>+</kbd>, <kbd>−</kbd>, <kbd>0</kbd> o pizzica.</dd></div>
      </dl>
    </div>
  {/if}
</section>
