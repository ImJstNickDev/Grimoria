<script lang="ts">
  import type NodeCanvas from './studio/NodeCanvas.svelte';
  import { blankLayout, studioNodeMime, type StudioLayout, type CanvasPoint } from './studio/canvas-model';
  import { presets, templates, instantiate, configurePreset, searchPrimitive, type Preset } from './studio/catalogue';
  import { DraftHistory } from './studio/history';
  import { ApiError } from '../../ui/api';
  import Undo from '@lucide/svelte/icons/undo-2';
  import Redo from '@lucide/svelte/icons/redo-2';
  import Panels from '@lucide/svelte/icons/panels-top-left';
  import { tick, untrack } from 'svelte';
  import { newCommandId } from '../../game/command';
  import Icon from '../../ui/Icon.svelte';
  import GitBranch from '@lucide/svelte/icons/git-branch';
  import ListTree from '@lucide/svelte/icons/list-tree';
  import Play from '@lucide/svelte/icons/play';
  import VariableIcon from '@lucide/svelte/icons/variable';
  import BlockIcon from './BlockIcon.svelte';
  import BlockFlow from './BlockFlow.svelte';
  import BlockParameters from './BlockParameters.svelte';
  import TypedValue from './TypedValue.svelte';
  import RunMonitor from './RunMonitor.svelte';
  import Audience from '../Audience.svelte';
  import NoticeFields from '../NoticeFields.svelte';
  import { commandWriter, message, read } from '../api';
  import { getNarrativeDrafts } from '../drafts';
  import { blankContent, contentPayload, defaultNotice, type DocumentView, type Program, type Revision, type Target } from '../model';
  import { engineMessage, validateGraph, type GraphIssue, type Run, type RunResult } from './engine-api';
  import { blankGraph, blockSlot, structureIssue, isGraphShape, choiceOptions, conditionUses, connectSync, duplicateBlock, renameCondition, insertBlock, moveBlock, newBlock, portsFor, primitive, removeBlock, reorderBlock, slotTarget,
    type Block, type Graph, type Primitive, type Registry, type Slot, type Variable } from './graph';

  let { campaignId, program, active, runs, onUpdate, onBack, onStart }: {
    campaignId: string; program: Program; active: boolean; runs: Run[]; onUpdate: () => void; onBack: () => void; onStart: (id: string) => void;
  } = $props();
  const drafts = getNarrativeDrafts();
  const restored = untrack(() => drafts.experience);
  let graph = $state.raw<Graph>(restored?.graph ?? blankGraph()), title = $state(restored?.title ?? '');
  let layout = $state.raw<StudioLayout>(restored?.layout ?? blankLayout());
  let mode = $state<'blocks' | 'nodes'>(restored?.mode ?? 'blocks');
  let canvasModule = $state<typeof import('./studio/NodeCanvas.svelte')>();
  let nodeCanvas = $state<ReturnType<typeof NodeCanvas>>();
  let paletteOpen = $state(true), propertiesOpen = $state(true), mobilePanel = $state<'palette' | 'properties'>();
  let collection = $state<'operations' | 'presets'>('operations'), showModels = $state(false);
  let conflict = $state(false);
  type Snapshot = { graph: Graph; layout: StudioLayout; title: string };
  let history = new DraftHistory<Snapshot>(), historyRevision = $state(0);
  const canUndo = $derived.by(() => { void historyRevision; return history.canUndo; });
  const canRedo = $derived.by(() => { void historyRevision; return history.canRedo; });
  let unsupported = $state<unknown>(restored?.unsupported);
  let documentId = $state(restored?.documentId), revision = $state(restored?.revision), publishedVersion = $state(restored?.publishedVersion), saved = $state(restored?.saved ?? '');
  let registry = $state<Registry>();
  let registryError = $state(''), reloadRegistry = $state(0);
  let selected = $state<string>(), folded = $state<string[]>([]), slot = $state<Slot>(null), slotLabel = $state('Inizio dell’esperienza');
  let pane = $state<'palette' | 'block' | 'variables' | 'validation'>('palette');
  let screen = $state<'build' | 'simulation' | 'send'>('build');
  let placement = $state<{ mode: 'move' | 'duplicate'; id: string; label: string }>();
  let dragging = $state(false);
  let pendingInsert = $state<Primitive>(), pendingBlock = $state.raw<Block>(), search = $state('');
  let busy = $state(false), status = $state(''), error = $state(''), issues = $state<GraphIssue[]>([]), validated = $state('');
  let simulationId = $state(''), count = $state(2);
  let targets = $state<Target[]>([]), all = $state(false), notice = $state(defaultNotice());
  let inspector = $state<HTMLElement>(), desktopPalette = $state<HTMLElement>(), header = $state<HTMLElement>(), canvas = $state<HTMLElement>();
  const saveDraft = commandWriter(), launch = commandWriter(), simulate = commandWriter();
  const fingerprint = $derived(JSON.stringify([title.trim(), (unsupported === undefined ? graph : unsupported), layout]));
  const dirty = $derived(!!(documentId || title || graph.nodes.length || graph.variables.length || layout.groups.length) && saved !== fingerprint);
  const reason = $derived(registry ? structureIssue(graph, registry) : undefined);
  const supported = $derived(unsupported === undefined && graph.version === 1 && (!registry || (graph.registryVersion === registry.version && graph.nodes.every(n => primitive(registry!, n)?.version === n.version))));
  const structural = $derived(!!registry && supported && !reason);
  const nodeMode = $derived(mode === 'nodes' || (!!registry && !structural && supported));
  $effect(() => { if (nodeMode && !canvasModule) import('./studio/NodeCanvas.svelte').then(component => canvasModule = component); });
  const definition = $derived(registry?.primitives.find((item) => item.id === block?.op));
  const block = $derived(graph.nodes.find((item) => item.id === selected));
  const converged = $derived(graph.edges.filter((edge) => edge.to === selected).length > 1);
  const currentIssues = $derived(issues.filter((issue) => issue.nodeId === selected));
  const matching = $derived(registry?.primitives.filter((item) => {
    const words = search.toLocaleLowerCase('it').trim();
    const occupied = !!slotTarget(graph, slot);
    return (nodeMode || !occupied || item.ports.length > 0) && searchPrimitive(item, words, registry?.categories?.find(c => c.id === item.category)?.label);
  }) ?? []);
  const labels: Record<Variable['type'], string> = { text: 'Testo', integer: 'Intero', number: 'Numero', boolean: 'Vero o falso', choice: 'Scelta singola', choiceSet: 'Elenco di scelte', choices: 'Elenco di scelte', rollResult: 'Esito di un tiro', reference: 'Riferimento narrativo' };
  const scopeLabels = { player: 'Giocatore', group: 'Gruppo' };

  $effect(() => {
    void reloadRegistry;
    if (!active || registry) return;
    const ctl = new AbortController();
    registryError = '';
    read<Registry>(campaignId, '/engine/registry', ctl.signal).then((result) => {
      if (!ctl.signal.aborted) registry = result;
    }).catch((failure) => { if (!ctl.signal.aborted) registryError = message(failure); });
    return () => ctl.abort();
  });
  $effect(() => {
    drafts.experience = { title, graph, layout, mode, unsupported: $state.snapshot(unsupported), documentId, revision, publishedVersion, saved };
  });

  export function openDraft(doc?: DocumentView, duplicate = false, prior?: Revision) {
    const content = prior?.content ?? doc?.content;
    if (busy) return false;
    if (!duplicate && (!doc || (doc.id === documentId && prior?.id === publishedVersion && (dirty || doc.revision === revision)))) {
      void focusHeader();
      return true;
    }
    if (dirty && !window.confirm('Scartare le modifiche a questa esperienza?')) return false;
    reset();
    title = content?.title ? content.title + (duplicate ? ' (copia)' : '') : '';
    layout = structuredClone($state.snapshot(content?.editorLayout ?? blankLayout()));
    const experience = content?.experience;
    if (isGraphShape(experience)) graph = JSON.parse(JSON.stringify(experience));
    else if (experience !== undefined) unsupported = JSON.parse(JSON.stringify(experience));
    documentId = duplicate ? undefined : doc?.id;
    revision = duplicate ? undefined : doc?.revision;
    publishedVersion = duplicate ? undefined : prior?.id;
    saved = duplicate ? '' : JSON.stringify([title.trim(), (unsupported === undefined ? graph : unsupported), layout]);
    if (graph.entry) { selected = graph.entry; pane = 'block'; }
    void focusHeader();
    return true;
  }
  export function newDraft() {
    if (busy || (dirty && !window.confirm('Scartare le modifiche a questa esperienza?'))) return false;
    reset();
    void focusHeader();
    return true;
  }
  function reset() {
    history = new DraftHistory<Snapshot>(); historyRevision++; layout = blankLayout(); mode = 'blocks'; mobilePanel = undefined; showModels = false; conflict = false;
    graph = blankGraph(); unsupported = undefined; title = ''; documentId = undefined; revision = undefined; publishedVersion = undefined; saved = '';
    selected = undefined; folded = []; slot = null; slotLabel = 'Inizio dell’esperienza'; pane = 'palette'; screen = 'build';
    placement = undefined; pendingInsert = undefined; pendingBlock = undefined; search = ''; status = ''; error = ''; issues = []; validated = ''; simulationId = ''; targets = []; all = false; notice = defaultNotice();
  }
  async function focusHeader() {
    await tick();
    header?.focus({ preventScroll: true });
    header?.scrollIntoView({ block: 'start' });
  }
  async function focusInspector() {
    await tick();
    if (nodeMode && matchMedia('(max-width: 1150px)').matches) { inspector?.focus({preventScroll:true}); return; }
    if (pane === 'palette' && matchMedia('(min-width: 1200px)').matches) desktopPalette?.focus({ preventScroll: true });
    else inspector?.focus({ preventScroll: true });
    if (matchMedia('(max-width: 760px)').matches) inspector?.scrollIntoView({ block: 'start' });
  }
  function select(id: string, focus = true) {
    selected = id;
    pane = 'block';
    error = '';
    if (focus) void focusInspector();
  }
  async function issueTarget(issue: GraphIssue) {
    if (!issue.nodeId) return;
    folded = [];
    select(issue.nodeId, false);
    await tick();
    if (nodeMode) { nodeCanvas?.centerNode(issue.nodeId); mobilePanel = 'properties'; propertiesOpen = true; }
    canvas?.querySelector<HTMLElement>('[data-block-id="' + CSS.escape(issue.nodeId) + '"]')?.scrollIntoView({ block: 'nearest' });
    await focusInspector();
    const field = issue.field ? inspector?.querySelector<HTMLElement>('[data-parameter="' + CSS.escape(issue.field) + '"]') : undefined;
    field?.querySelector<HTMLElement>('input,select,textarea,button')?.focus({ preventScroll: true });
  }
  function returnToFlow() {
    const node = selected ? canvas?.querySelector<HTMLElement>('[data-block-id="' + CSS.escape(selected) + '"] button') : canvas;
    node?.focus({ preventScroll: true });
    node?.scrollIntoView({ block: 'center' });
  }
  function toggleFold(key: string) {
    folded = folded.includes(key) ? folded.filter((item) => item !== key) : [...folded, key];
  }
  const snapshot = (): Snapshot => ({ graph, layout, title });
  function remember(key?: string) {
    history.record(snapshot(), key); historyRevision++;
  }
  function restore(direction: 'undo' | 'redo') {
    if (busy || !supported) return;
    const value = history[direction](snapshot());
    if (!value) return;
    graph = value.graph; layout = value.layout; title = value.title; historyRevision++;
    if (!graph.nodes.some(n => n.id === selected)) selected = undefined;
    issues = []; validated = ''; status = ''; error = '';
  }
  function keys(event: KeyboardEvent) {
    const target = event.target as HTMLElement;
    if (event.defaultPrevented || target.closest('input,textarea,select,[contenteditable=true],[role=textbox]')) return;
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'z' && !event.altKey && screen === 'build') {
      event.preventDefault(); restore(event.shiftKey ? 'redo' : 'undo');
    }
    if (event.key === 'Escape') { mobilePanel = undefined; showModels = false; }
  }
  function chooseMode(next: 'blocks' | 'nodes') {
    if (next === 'blocks' && !structural) { error = reason || 'Questa versione richiede un editor aggiornato.'; return; }
    mode = next; screen = 'build'; showModels = false; mobilePanel = undefined; placement = undefined;
    error = ''; pendingInsert = undefined; pendingBlock = undefined;
    if (slot && !graph.nodes.some(n => n.id === slot?.from)) slot = null;
  }
  function changeLayout(next: StudioLayout) {
    if (!supported || busy) return;
    if (next.groups !== layout.groups || next.positions !== layout.positions) remember();
    layout = next;
  }
  function applyCanvas(next: Graph, positions: StudioLayout) {
    if (!supported || busy) return;
    replace(next); layout = positions;
  }
  function freeNode(node: Block, point?: CanvasPoint) {
    const at = point ?? nodeCanvas?.addPosition() ?? { x: 0, y: 0 };
    applyCanvas({ ...graph, entry: graph.entry || node.id, nodes: [...graph.nodes, node] }, { ...layout, positions: { ...layout.positions, [node.id]: at } });
    select(node.id, false); mobilePanel = undefined;
    if (!point) tick().then(() => nodeCanvas?.centerNode(node.id));
  }
  function addOp(op: string, point: CanvasPoint) {
    const definition = registry?.primitives.find(p => p.id === op);
    if (definition) freeNode(newBlock(definition), point);
  }
  function fromTemplate(template: typeof templates[number]) {
    if (!registry || busy || (dirty && !window.confirm('Scartare le modifiche locali e creare una nuova bozza dal modello?'))) return;
    const nextMode = mode;
    reset(); mode = nextMode;
    title = template.name; graph = instantiate(template, registry); select(graph.entry, false); showModels = false;
  }
  function fromPreset(item: Preset) {
    if (!registry) return;
    const definition = registry.primitives.find(p => p.id === item.op);
    if (definition) add(definition, undefined, configurePreset(item, registry));
  }
  function togglePanel(panel: 'palette' | 'properties') {
    if (matchMedia('(max-width: 1150px)').matches) {
      mobilePanel = mobilePanel === panel ? undefined : panel;
    } else if (panel === 'palette') paletteOpen = !paletteOpen;
    else propertiesOpen = !propertiesOpen;
    if (panel === 'properties' && pane === 'palette') pane = 'block';
  }
  function replace(next: Graph, key?: string) {
    if (next === graph) return;
    remember(key);
    if (next.nodes.length < graph.nodes.length) {
      const ids = new Set(next.nodes.map(n => n.id));
      layout = { ...layout, positions: Object.fromEntries(Object.entries(layout.positions).filter(([id]) => ids.has(id))),
        groups: layout.groups.map(g => ({ ...g, nodes: g.nodes.filter(id => ids.has(id)) })).filter(g => g.nodes.length) };
    }
    graph = next;
    issues = [];
    validated = '';
    status = '';
    error = '';
  }
  function target(next: Slot, label: string) {
    if (busy) return;
    if (placement) {
      const source = graph.nodes.find((item) => item.id === placement?.id);
      if (!source) return;
      const via = continuation(source);
      let id = '';
      const changed = placement.mode === 'move'
        ? moveBlock(graph, source.id, next, via)
        : duplicateBlock(graph, source.id, next, via, (old) => {
          const generated = newCommandId();
          if (old === source.id) id = generated;
          return generated;
        });
      if (changed === graph) {
        error = 'Scegli un altro punto d’inserimento. Le diramazioni complete richiedono un’uscita libera.';
        return;
      }
      replace(changed);
      placement = undefined;
      select(id || source.id, false);
      return;
    }
    slot = next;
    slotLabel = label;
    pane = 'palette';
    pendingInsert = undefined;
    search = '';
    error = '';
    void focusInspector();
  }
  function add(item: Primitive, continuationPort?: string, configured?: Block) {
    if (busy) return;
    const created = configured ?? (continuationPort ? pendingBlock : undefined) ?? newBlock(item);
    if (nodeMode) { freeNode(created); return; }
    const ports = registry ? portsFor(registry, created) : [];
    if (slotTarget(graph, slot) && ports.length > 1 && !continuationPort) {
      pendingInsert = item; pendingBlock = created;
      return;
    }
    const inserted = insertBlock(graph, slot, created, continuationPort ?? ports[0]?.id);
    if (inserted === graph) return;
    replace(inserted);
    pendingInsert = undefined;
    if (ports[0]) { slot = { from: created.id, port: continuationPort ?? ports[0].id }; slotLabel = ports.length === 1 ? 'Dopo «' + item.label + '»' : ports.find((port) => port.id === slot?.port)?.label ?? ports[0].label; }
    select(created.id);
  }
  function join(id: string) {
    if (!registry) return;
    const linked = connectSync(graph, registry, slot, id);
    if (linked !== graph) { replace(linked); select(id); }
    else error = 'Scegli un ricongiungimento successivo a questo ramo.';
  }
  function continuation(item?: Block) {
    if (!item || !registry || graph.edges.filter((edge) => edge.to === item.id).length > 1) return;
    const ports = portsFor(registry, item);
    if (ports.length === 1 && ports[0].id === 'next') return 'next';
  }
  function drag(event: DragEvent, id: string) {
    if (busy || !event.dataTransfer || graph.edges.filter((edge) => edge.to === id).length > 1) { event.preventDefault(); return; }
    event.dataTransfer.effectAllowed = 'move';
    event.dataTransfer.setData('text/plain', id);
    dragging = true;
    placement = { mode: 'move', id, label: 'Sposta qui' };
  }
  function endDrag() {
    if (dragging) placement = undefined;
    dragging = false;
  }
  function action(mode: 'move' | 'duplicate') {
    if (!block) return;
    const via = continuation(block);
    if (mode === 'duplicate' && via) {
      const copyId = newCommandId();
      replace(duplicateBlock(graph, block.id, { from: block.id, port: via }, via, () => copyId));
      select(copyId);
      return;
    }
    placement = { mode, id: block.id, label: mode === 'move' ? 'Sposta qui' : 'Duplica qui' };
    if (matchMedia('(max-width: 760px)').matches) header?.scrollIntoView({ block: 'start' });
  }
  function remove() {
    if (!block) return;
    const via = continuation(block);
    if (!via && graph.edges.some((edge) => edge.from === block?.id) && !window.confirm('Rimuovere il blocco e tutti i suoi rami?')) return;
    replace(removeBlock(graph, block.id, via));
    selected = undefined;
    target(null, 'Inizio dell’esperienza');
  }
  function reorder(direction: 'up' | 'down') {
    if (!block || !continuation(block)) return;
    const neighbor = direction === 'up' ? blockSlot(graph, block.id)?.from : slotTarget(graph, { from: block.id, port: 'next' });
    if (!continuation(graph.nodes.find((item) => item.id === neighbor)) || !neighbor) return;
    const before = direction === 'up' ? neighbor : block.id;
    const after = direction === 'up' ? block.id : neighbor;
    replace(reorderBlock(graph, before, after, 'next', 'next'));
  }
  function patch(changes: Record<string, unknown>) {
    if (!block || !registry || busy) return;
    const params = { ...block.params };
    for (const [id, value] of Object.entries(changes)) {
      if (value === undefined) delete params[id];
      else params[id] = value;
    }
    const next = { ...block, params };
    const available = portsFor(registry, next);
    if (!nodeMode && graph.edges.some((edge) => edge.from === block?.id && !available.some((port) => port.id === edge.port))) {
      error = 'Sposta o rimuovi i blocchi dall’uscita che stai disattivando.';
      return;
    }
    replace({ ...graph, nodes: graph.nodes.map((item) => item.id === next.id ? next : item) }, next.id + ':' + Object.keys(changes).join(','));
    if (graph.edges.some(e => e.from === next.id && !available.some(p => p.id === e.port))) status = 'Il ramo è conservato. Ricollega o rimuovi l’uscita disattivata, oppure annulla la modifica.';
  }
  function addVariable() {
    let next = graph.variables.length + 1;
    while (graph.variables.some((item) => item.id === 'variabile_' + next)) next++;
    replace({ ...graph, variables: [...graph.variables, { id: 'variabile_' + next, type: 'text', scope: 'player', initial: '' }] });
  }
  function used(id: string) {
    return graph.nodes.some(({ params }) => params.variable === id || conditionUses(params.condition, id));
  }
  function variable(index: number, patch: Partial<Variable>) {
    const original = graph.variables[index];
    const next = { ...original, ...patch };
    if (patch.id !== undefined && (!/^[a-zA-Z0-9._-]{1,48}$/.test(patch.id) || graph.variables.some((item, position) => position !== index && item.id === patch.id))) {
      error = 'Usa un nome univoco senza spazi per la variabile.';
      return false;
    }
    const nodes = patch.id !== undefined && patch.id !== original.id ? graph.nodes.map((item) => {
      const params = { ...item.params };
      if (params.variable === original.id) params.variable = patch.id;
      if (conditionUses(params.condition, original.id)) params.condition = renameCondition(params.condition, original.id, patch.id!);
      return { ...item, params };
    }) : graph.nodes;
    if (patch.type && patch.type !== original.type && original.initial !== undefined) {
      if (original.initial !== '' && !window.confirm('Cambiare tipo e rimuovere il valore iniziale? Puoi annullare la modifica.')) return false;
      delete next.initial;
    }
    replace({ ...graph, nodes, variables: graph.variables.map((item, position) => position === index ? next : item) });
    return true;
  }
  async function save(source = $state.snapshot((unsupported === undefined ? graph : unsupported)) as Graph, currentTitle = title.trim(), key = fingerprint) {
    if (documentId && revision && saved === key && !publishedVersion) return { id: documentId, revision };
    const value = await saveDraft<{ id: string; revision: string }>(campaignId, '/library', 'POST', program.membershipEpoch, {
      documentId, expectedRevision: revision, content: contentPayload({ ...blankContent(), title: currentTitle, kind: 'experience', experience: source, editorLayout: layout }),
    });
    documentId = value.id;
    revision = value.revision;
    publishedVersion = undefined;
    saved = key;
    return value;
  }
  async function resolveConflict(copy: boolean) {
    if (!documentId || busy) return;
    if (copy) {
      documentId = undefined; revision = undefined; publishedVersion = undefined; saved = ''; conflict = false;
      title = (title.slice(0, 152) + ' (copia)').trim();
      await submit('save'); return;
    }
    try {
      const current = await read<DocumentView>(campaignId, '/library/' + encodeURIComponent(documentId));
      if (!window.confirm('Aprire la versione aggiornata e scartare queste modifiche locali?')) return;
      reset(); openDraft(current);
    } catch (failure) { error = engineMessage(failure); }
  }
  async function check() {
    const snapshot = $state.snapshot((unsupported === undefined ? graph : unsupported)) as Graph;
    const key = fingerprint;
    const result = await validateGraph(campaignId, snapshot);
    issues = result.issues;
    validated = key;
    if (issues.some((issue) => issue.severity !== 'warning')) {
      screen = 'build'; pane = 'validation'; propertiesOpen = true; if (nodeMode) mobilePanel = 'properties'; void focusInspector();
      return false;
    }
    return true;
  }
  async function submit(action: 'save' | 'check' | 'simulate' | 'send') {
    if (busy || (!supported && action !== 'check') || (action !== 'check' && !title.trim())) return;
    busy = true; error = ''; status = '';
    try {
      if (action === 'save') {
        await save(); status = 'Bozza salvata in Libreria.'; onUpdate();
      } else {
        if (action === 'check') { pane = 'validation'; propertiesOpen = true; if (nodeMode) mobilePanel = 'properties'; }
        if (!(await check())) return;
        if (action === 'simulate') {
          simulationId = (await simulate<RunResult>(campaignId, '/engine/simulations', 'POST', program.membershipEpoch, {
            graph: $state.snapshot(unsupported === undefined ? graph : unsupported), title: title.trim(), participants: count,
          })).id;
          onUpdate();
        } else if (action === 'send') {
          const historical = publishedVersion && documentId && !dirty;
          const doc = historical ? { id: documentId!, revision: publishedVersion! } : await save();
          const started = await launch<RunResult>(campaignId, '/engine/runs', 'POST', program.membershipEpoch, {
            documentId: doc.id, revision: doc.revision, source: historical ? 'published' : 'draft', all: false,
            recipients: $state.snapshot(targets), expectedProgramRevision: program.programRevision, notice: $state.snapshot(notice),
          });
          screen = 'build'; onUpdate(); onStart(started.id);
        }
      }
    } catch (failure) {
      error = engineMessage(failure);
      if (documentId && failure instanceof ApiError && failure.status === 409 && action === 'save') conflict = true;
      if (action === 'send') onUpdate();
    } finally { busy = false; }
  }
</script>

{#snippet palette(registry: Registry, wide: boolean)}
          <header>{#if !nodeMode}<p class="ne-kicker">{slotLabel}</p>{/if}<h3>{nodeMode ? 'Libreria dei nodi' : wide ? 'Blocchi' : 'Aggiungi blocco'}</h3></header>
          {#if pendingInsert}
            {@const pending = pendingInsert}
            <p>Scegli l’uscita su cui mantenere il seguito del percorso.</p>
            <div class="ne-port-pick">{#each portsFor(registry, pendingBlock ?? newBlock(pending, 'preview')) as port (port.id)}<button type="button" onclick={() => add(pending, port.id)}>{port.label}<Icon name="chevron-right" size={17} /></button>{/each}</div>
            <button type="button" class="n-link" onclick={() => pendingInsert = undefined}>Torna ai blocchi</button>
          {:else}
            {#if !nodeMode && slot && !slotTarget(graph, slot) && graph.nodes.some((node) => node.op === 'sync')}
              <label>Collega a un ricongiungimento<select value="" onchange={(event) => { if (event.currentTarget.value) join(event.currentTarget.value); event.currentTarget.value = ''; }}>
                <option value="">Scegli nel percorso</option>{#each graph.nodes.filter((node) => node.op === 'sync') as item (item.id)}<option value={item.id}>Ricongiungimento {graph.nodes.filter((node) => node.op === 'sync').indexOf(item) + 1}</option>{/each}
              </select></label>
            {/if}
            <div class="ns-palette-tabs" role="group" aria-label="Catalogo"><button type="button" aria-pressed={collection === 'operations'} onclick={() => collection = 'operations'}>Operazioni</button><button type="button" aria-pressed={collection === 'presets'} onclick={() => collection = 'presets'}>Preset</button></div>
            <label class="ne-search">Cerca {collection === 'presets' ? 'preset' : nodeMode ? 'nodo' : 'blocco'}<input type="search" placeholder="Per nome o funzione…" bind:value={search} /></label>
            {#if collection === 'presets'}
              <div class="ne-palette">{#each presets.filter(p => (p.name + ' ' + p.description).toLocaleLowerCase('it').includes(search.toLocaleLowerCase('it').trim())) as item}
                <button type="button" class="ne-palette-item" onclick={() => fromPreset(item)}><span class="ne-block-glyph"><BlockIcon op={item.op} size={19}/></span><span><strong>{item.name}</strong><small>{item.description}</small></span></button>
              {:else}<p>Nessun preset corrisponde alla ricerca.</p>{/each}</div>
            {:else}<div class="ne-palette">{#each registry.categories ?? [] as category (category.id)}
              {@const items = matching.filter((item) => item.category === category.id)}
              {#if items.length}<div class="ne-palette-group"><h4>{category.label}</h4>
                {#each items as item (item.id)}<button type="button" class="ne-palette-item" title={item.description} disabled={busy} data-category={item.category} draggable={nodeMode && !busy} ondragstart={(e) => { e.dataTransfer?.setData(studioNodeMime, item.id); }} onclick={() => add(item)}><span class="ne-block-glyph"><BlockIcon op={item.id} size={19} /></span><span><strong>{item.label}</strong><small>{item.description}</small></span><Icon name="plus" size={17} /></button>{/each}
              </div>{/if}
            {/each}{#if !matching.length}<p class="n-empty">Nessun blocco corrisponde alla ricerca.</p>{/if}</div>{/if}
          {/if}
{/snippet}

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section class="ne-editor" onkeydown={keys} class:ns-nodes={nodeMode} aria-label="Editor dell’esperienza" aria-busy={busy} data-pwa-update-blocked={dirty || busy ? '' : undefined}>
  <header class="ne-editor-header" bind:this={header} tabindex="-1">
    <div class="ne-editor-top"><button class="n-link" type="button" onclick={onBack}><Icon name="arrow-left" size={17} />Libreria</button>
      <span class="ne-draft-state" class:ne-unsaved={dirty}><span></span>{publishedVersion ? 'Revisione pubblicata' : dirty ? 'Modifiche da salvare' : documentId ? 'Bozza salvata' : 'Nuova esperienza'}</span>
    </div>
    <div class="ne-editor-main">
      <div class="ne-editor-name"><div class="ne-editor-emblem"><ListTree size={26} strokeWidth={1.5} aria-hidden="true" /></div><label>Esperienza interattiva<input aria-label="Titolo dell’esperienza" placeholder="Dai un titolo alla storia" maxlength="160" value={title} oninput={(event) => { remember('title'); title = event.currentTarget.value; }} disabled={busy || !supported} /></label></div>
      <div class="ns-mode" role="group" aria-label="Modalità di composizione">
        <button type="button" aria-pressed={!nodeMode} onclick={() => chooseMode('blocks')}><ListTree size={16}/>Blocchi</button>
        <button type="button" aria-pressed={nodeMode} onclick={() => chooseMode('nodes')} disabled={!supported}><GitBranch size={16}/>Nodi</button>
      </div>
      <div class="ne-editor-actions">
        <button type="button" disabled={busy || !title.trim() || !supported} onclick={() => submit('save')}>{publishedVersion ? 'Salva come bozza' : 'Salva bozza'}</button>
        <button type="button" class:ne-action-selected={screen === 'simulation'} disabled={busy || !registry || !supported} onclick={() => { showModels = false; screen = screen === 'simulation' ? 'build' : 'simulation'; error = ''; }}><Icon name="eye" size={17} />Simulazione</button>
        <button type="button" class="n-primary" disabled={busy || !registry || !supported} onclick={() => { showModels = false; screen = screen === 'send' ? 'build' : 'send'; error = ''; }}><Icon name="radio" size={17} />Prepara Diretta</button>
      </div>
    </div>
  </header>
  {#if error}<p class="ne-feedback campaign-problem" role="alert">{error}</p>{/if}
  {#if conflict}<div class="ns-conflict"><button type="button" onclick={() => resolveConflict(true)}>Salva le mie modifiche in una copia</button><button type="button" onclick={() => resolveConflict(false)}>Riapri la bozza aggiornata</button></div>{/if}
  {#if status}<p class="ne-feedback" role="status"><Icon name="check" size={16} />{status}</p>{/if}
  {#if !registry}
    <div class="ne-editor-waiting">{#if registryError}<p class="campaign-problem" role="alert">{registryError}</p><button type="button" onclick={() => reloadRegistry++}>Riprova</button>{:else}<p role="status">Apertura del registro dei blocchi…</p>{/if}</div>
  {:else if !supported}
    <p role="status">La versione di questa esperienza richiede un editor aggiornato. La definizione è conservata in Libreria.</p>
  {:else if showModels}
    <section class="ns-template-list"><header><h3>Da quale storia vuoi partire?</h3><button type="button" class="n-link" onclick={() => showModels = false}>Torna alla bozza</button></header>
      {#each templates as item}<button class="ns-template" type="button" onclick={() => fromTemplate(item)}>
        <span class="ne-block-glyph"><BlockIcon op={item.icon}/></span><span><strong>{item.name}</strong><small>{item.description}</small></span><Icon name="chevron-right" size={16}/>
      </button>{/each}
    </section>
  {:else if screen === 'send'}
    <div class="ne-launch">
      <header><span class="ne-block-glyph" data-category="control"><Icon name="radio" /></span><div><h3>Prepara la Diretta</h3><p>Scegli il pubblico e la notifica che accompagna le interazioni.</p></div></header>
      <fieldset disabled={busy} class="ne-launch-fields"><Audience people={program.recipients ?? []} bind:targets bind:all charactersOnly /><NoticeFields bind:value={notice} experience /></fieldset>
      <div class="n-actions"><button type="button" onclick={() => screen = 'build'}>Torna alla composizione</button><button type="button" class="n-primary" disabled={busy || !title.trim() || !targets.length} onclick={() => submit('send')}>Avvia in Diretta{targets.length ? ` · ${targets.length}` : ''}</button></div>
    </div>
  {:else if screen === 'simulation'}
    <div class="ne-launch ne-simulation">
      <header><span class="ne-block-glyph" data-category="presentation"><Play size={20} aria-hidden="true" /></span><div><h3>Simulazione privata</h3><p>Prova i passaggi con giocatori virtuali. La Diretta della campagna resta disponibile al tavolo.</p></div></header>
      <div class="ne-simulation-actions"><label>Giocatori di prova<input type="number" min="1" max="8" step="1" bind:value={count} /></label>
        <button type="button" class="n-primary" disabled={busy || !title.trim() || !count || count < 1 || count > 8} onclick={() => submit('simulate')}>{simulationId ? 'Nuova prova' : 'Avvia la prova'}</button><button type="button" onclick={() => screen = 'build'}>Torna alla composizione</button></div>
      {#if simulationId}{#if runs.some((item) => item.id === simulationId)}<RunMonitor {campaignId} epoch={program.membershipEpoch} {runs} {onUpdate} simulation focusId={simulationId} />{:else}<p role="status">Preparazione dell’anteprima…</p>{/if}{/if}
    </div>
  {:else}
    <div class="ne-editor-toolbar"><div class="ne-editor-tools"><button type="button" class="n-link" class:ne-action-selected={pane === 'palette'} aria-expanded={nodeMode ? (mobilePanel === 'palette' || paletteOpen) : pane === 'palette'} onclick={() => nodeMode ? togglePanel('palette') : target(slot, slotLabel)}><Icon name="plus" size={17} />{nodeMode ? 'Libreria nodi' : 'Blocchi'}</button><button type="button" class="n-link" class:ne-action-selected={pane === 'variables'} onclick={() => { pane = 'variables'; propertiesOpen = true; mobilePanel = 'properties'; void focusInspector(); }}><VariableIcon size={18} aria-hidden="true" />Variabili</button><button type="button" class="n-link" class:ne-action-selected={pane === 'validation'} disabled={busy} onclick={() => { propertiesOpen = true; mobilePanel = 'properties'; void submit('check'); void focusInspector(); }}><Icon name="check" size={17} />Verifica{issues.length ? ` (${issues.length})` : ''}</button>
      <button type="button" class="n-link" onclick={() => { showModels = true; }}><Panels size={16}/>Modelli</button>
      {#if nodeMode}<button type="button" class="n-link" onclick={() => togglePanel('properties')}>Proprietà</button>{/if}
    </div><div class="ns-history"><button type="button" aria-label="Annulla modifica" title="Annulla modifica" disabled={!canUndo || busy} onclick={() => restore('undo')}><Undo size={17}/></button><button type="button" aria-label="Ripristina modifica" title="Ripristina modifica" disabled={!canRedo || busy} onclick={() => restore('redo')}><Redo size={17}/></button></div><small>{graph.nodes.length} {nodeMode ? (graph.nodes.length === 1 ? 'nodo' : 'nodi') : (graph.nodes.length === 1 ? 'blocco' : 'blocchi')}</small></div>
    {#if placement && !dragging}<div class="ne-placement" role="status"><GitBranch size={19} aria-hidden="true" /><span>Scegli il punto in cui {placement.mode === 'move' ? 'spostare' : 'duplicare'} il blocco.</span><button type="button" onclick={() => placement = undefined}>Annulla</button></div>{/if}
    <div class="ne-editor-body" class:ns-workspace={nodeMode} class:ns-no-palette={!paletteOpen} class:ns-no-properties={!propertiesOpen || (!block && pane !== 'variables' && pane !== 'validation')} data-panel={mobilePanel}>
      <section class="ne-desktop-palette" aria-label="Libreria dei blocchi" bind:this={desktopPalette} tabindex="-1">{#if nodeMode}<button class="ns-close n-link" type="button" onclick={() => mobilePanel = undefined}>Chiudi libreria</button>{/if}{@render palette(registry, true)}</section>
      <section class="ne-canvas" aria-label="Percorso dell’esperienza" bind:this={canvas} tabindex="-1">
        {#if nodeMode}
          {#if canvasModule}
            <canvasModule.default bind:this={nodeCanvas} {graph} {registry} {layout} {selected} {issues} readonly={busy}
              onselect={(id) => { select(id, false); }} onchange={applyCanvas} onlayout={changeLayout} onadd={addOp}/>
          {:else}<p role="status">Apertura del canvas…</p>{/if}
        {:else}
        <header class="ne-canvas-heading"><div><GitBranch size={19} aria-hidden="true" /><h3>Percorso</h3></div>{#if folded.length}<button type="button" class="n-link" onclick={() => folded = []}>Espandi tutto</button>{/if}</header>
          {#if !graph.nodes.length}<div class="ne-empty-flow"><p>Da dove inizia la storia?</p>Inserisci il primo blocco per creare il percorso.</div>{/if}
          <BlockFlow {graph} {registry} people={program.recipients ?? []} {issues} {selected} focusSlot={pane === 'palette' ? slot : undefined} {placement} {dragging} onDrag={drag} onDragEnd={endDrag} isCollapsed={(key) => folded.includes(key)} onSelect={select} onCollapse={toggleFold} onInsert={target} />
        {/if}
      </section>
      <section class="ne-inspector" aria-label="Pannello di modifica" bind:this={inspector} tabindex="-1">
        {#if nodeMode}<button class="ns-close n-link" type="button" onclick={() => mobilePanel = undefined}>Torna al canvas</button>{/if}
        <button type="button" class="n-link ne-return-flow" onclick={returnToFlow}><Icon name="arrow-left" size={17} />Torna al percorso</button>
        {#if pane === 'palette'}
          <div class="ne-responsive-palette">{@render palette(registry, false)}</div>
          <div class="ne-wide-context"><p class="ne-kicker">{slotLabel}</p><h3>Proprietà del blocco</h3><p>Seleziona un passaggio per modificarne le proprietà.</p></div>
        {:else if pane === 'block' && block}
          <header class="ne-inspector-block" data-category={definition?.category}><span class="ne-block-glyph"><BlockIcon op={block.op} /></span><div><p class="ne-kicker">Impostazioni del blocco</p><h3>{definition?.label ?? block.op}</h3></div></header>
          {#if definition}<p class="ne-inspector-description">{definition.description}</p>{/if}
          {#if currentIssues.length}<ul class="ne-block-errors">{#each currentIssues as issue}<li>{issue.message}</li>{/each}</ul>{/if}
          {#if definition && supported}<fieldset class="ne-parameter-fields" disabled={busy}>
              {#key block.id}<BlockParameters {campaignId} {graph} people={program.recipients ?? []} {block} description={definition} advanced={nodeMode} onChange={patch} />{/key}
            </fieldset>
            {#if !nodeMode}{#if converged}<p>Questo ricongiungimento è condiviso da più rami.</p>{:else}<div class="ne-block-actions">
              <button type="button" disabled={busy} onclick={() => action('duplicate')}>Duplica</button><button type="button" disabled={busy} onclick={() => action('move')}>Sposta</button>
              {#if continuation(block)}<button type="button" disabled={busy || !continuation(graph.nodes.find((item) => item.id === blockSlot(graph, block?.id ?? '')?.from))} onclick={() => reorder('up')}>Sali</button><button type="button" disabled={busy || !continuation(graph.nodes.find((item) => item.id === slotTarget(graph, { from: block?.id ?? '', port: 'next' })))} onclick={() => reorder('down')}>Scendi</button>{/if}
              <button type="button" class="ne-remove" disabled={busy} onclick={remove}>Rimuovi</button>
            </div>{/if}{/if}
          {/if}
        {:else if pane === 'variables'}
          <header><p class="ne-kicker">Logica del percorso</p><h3>Variabili</h3></header>
          <p>Conserva una scelta o un valore per il singolo giocatore o per il gruppo.</p>
          {#each graph.variables as item, index (index)}
            <fieldset class="ne-variable" disabled={!supported || busy}>
              <label>Nome<input maxlength="48" value={item.id} onchange={(event) => { if (!variable(index, { id: event.currentTarget.value.trim() })) event.currentTarget.value = item.id; }} /></label>
              <div class="ne-variable-fields"><label>Tipo<select aria-label="Tipo" value={item.type} onchange={(event) => { if (!variable(index, { type: event.currentTarget.value as Variable['type'] })) event.currentTarget.value = item.type; }}>{#each Object.entries(labels).filter(([id]) => id !== 'choices' || item.type === 'choices') as [id, label]}<option value={id}>{label}</option>{/each}</select></label>
                <label>Ambito<select aria-label="Ambito" value={item.scope} onchange={(event) => variable(index, { scope: event.currentTarget.value as Variable['scope'] })}>{#each Object.entries(scopeLabels) as [id, label]}<option value={id}>{label}</option>{/each}</select></label></div>
              <TypedValue {campaignId} label="Valore iniziale" type={item.type} value={item.initial} choices={choiceOptions(graph, item.id)} onChange={(value) => variable(index, { initial: value })} />
              {#each graph.nodes.filter(n => n.params.variable === item.id || conditionUses(n.params.condition, item.id)) as usage}
                <button type="button" class="n-link" onclick={() => issueTarget({nodeId:usage.id,message:''})}>Usata in {primitive(registry!,usage)?.label}</button>
              {/each}
              <button type="button" class="n-link" disabled={used(item.id)} onclick={() => replace({ ...graph, variables: graph.variables.filter((_, position) => position !== index) })}><Icon name="x" size={16} />Rimuovi variabile</button>
            </fieldset>
          {/each}
          <button type="button" class="n-link" disabled={!supported || busy} onclick={addVariable}><Icon name="plus" size={17} />Aggiungi variabile</button>
        {:else if pane === 'validation'}
          <header><p class="ne-kicker">Controllo del percorso</p><h3>Verifica</h3></header>
          {#if busy}<p role="status">Verifica in corso…</p>{:else if validated && !issues.length}<p class="ne-verified" role="status"><Icon name="check" size={19} />Il percorso è pronto per la simulazione.</p>
          {:else if issues.length}<ul class="ne-validation-list">{#each issues as issue}<li>
              {#if issue.nodeId}<button type="button" onclick={() => issueTarget(issue)}><Icon name="info" size={18} /><span><strong>{primitive(registry!, graph.nodes.find((node) => node.id === issue.nodeId) ?? { op: '' } as Block)?.label ?? 'Blocco'}{issue.port ? ' · ' + issue.port : ''}</strong>{issue.message}</span><Icon name="chevron-right" size={16} /></button>
              {:else}<p><Icon name="info" size={18} />{issue.message}</p>{/if}
            </li>{/each}</ul>
          {:else}<p>Controlla collegamenti, parametri e riferimenti prima della Diretta.</p>{/if}
        {/if}
      </section>
    </div>
  {/if}
</section>
