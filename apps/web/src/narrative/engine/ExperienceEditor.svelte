<script lang="ts">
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
  import { blankGraph, blockSlot, canEditStructure, isGraphShape, choiceOptions, conditionUses, connectSync, duplicateBlock, initialValue, renameCondition, insertBlock, moveBlock, newBlock, portsFor, primitive, removeBlock, reorderBlock, slotTarget,
    type Block, type Graph, type Primitive, type Registry, type Slot, type Variable } from './graph';

  let { campaignId, program, active, runs, onUpdate, onBack, onStart }: {
    campaignId: string; program: Program; active: boolean; runs: Run[]; onUpdate: () => void; onBack: () => void; onStart: (id: string) => void;
  } = $props();
  const drafts = getNarrativeDrafts();
  const restored = untrack(() => drafts.experience);
  let graph = $state<Graph>(restored?.graph ?? blankGraph()), title = $state(restored?.title ?? '');
  let unsupported = $state<unknown>(restored?.unsupported);
  let documentId = $state(restored?.documentId), revision = $state(restored?.revision), publishedVersion = $state(restored?.publishedVersion), saved = $state(restored?.saved ?? '');
  let registry = $state<Registry>();
  let registryError = $state(''), reloadRegistry = $state(0);
  let selected = $state<string>(), folded = $state<string[]>([]), slot = $state<Slot>(null), slotLabel = $state('Inizio dell’esperienza');
  let pane = $state<'palette' | 'block' | 'variables' | 'validation'>('palette');
  let screen = $state<'build' | 'simulation' | 'send'>('build');
  let placement = $state<{ mode: 'move' | 'duplicate'; id: string; label: string }>();
  let dragging = $state(false);
  let pendingInsert = $state<Primitive>(), search = $state('');
  let busy = $state(false), status = $state(''), error = $state(''), issues = $state<GraphIssue[]>([]), validated = $state('');
  let simulationId = $state(''), count = $state(2);
  let targets = $state<Target[]>([]), all = $state(false), notice = $state(defaultNotice());
  let inspector = $state<HTMLElement>(), desktopPalette = $state<HTMLElement>(), header = $state<HTMLElement>(), canvas = $state<HTMLElement>();
  const saveDraft = commandWriter(), launch = commandWriter(), simulate = commandWriter();
  const fingerprint = $derived(JSON.stringify([title.trim(), (unsupported === undefined ? graph : unsupported)]));
  const dirty = $derived(!!(title || graph.nodes.length || graph.variables.length) && saved !== fingerprint);
  const structural = $derived(!!registry && unsupported === undefined && canEditStructure(graph, registry));
  const definition = $derived(registry?.primitives.find((item) => item.id === block?.op));
  const block = $derived(graph.nodes.find((item) => item.id === selected));
  const converged = $derived(graph.edges.filter((edge) => edge.to === selected).length > 1);
  const currentIssues = $derived(issues.filter((issue) => issue.nodeId === selected));
  const matching = $derived(registry?.primitives.filter((item) => {
    const words = search.toLocaleLowerCase('it').trim();
    const occupied = !!slotTarget(graph, slot);
    return (!occupied || item.ports.length > 0) && (!words || [item.label, item.description].some((value) => value.toLocaleLowerCase('it').includes(words)));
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
    drafts.experience = { title, graph: $state.snapshot(graph), unsupported: $state.snapshot(unsupported), documentId, revision, publishedVersion, saved };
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
    const experience = content?.experience;
    if (isGraphShape(experience)) graph = JSON.parse(JSON.stringify(experience));
    else if (experience !== undefined) unsupported = JSON.parse(JSON.stringify(experience));
    documentId = duplicate ? undefined : doc?.id;
    revision = duplicate ? undefined : doc?.revision;
    publishedVersion = duplicate ? undefined : prior?.id;
    saved = duplicate ? '' : JSON.stringify([title.trim(), (unsupported === undefined ? graph : unsupported)]);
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
    graph = blankGraph(); unsupported = undefined; title = ''; documentId = undefined; revision = undefined; publishedVersion = undefined; saved = '';
    selected = undefined; folded = []; slot = null; slotLabel = 'Inizio dell’esperienza'; pane = 'palette'; screen = 'build';
    placement = undefined; pendingInsert = undefined; search = ''; status = ''; error = ''; issues = []; validated = ''; simulationId = ''; targets = []; all = false; notice = defaultNotice();
  }
  async function focusHeader() {
    await tick();
    header?.focus({ preventScroll: true });
    header?.scrollIntoView({ block: 'start' });
  }
  async function focusInspector() {
    await tick();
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
    canvas?.querySelector<HTMLElement>('[data-block-id="' + CSS.escape(issue.nodeId) + '"]')?.scrollIntoView({ block: 'nearest' });
    await focusInspector();
  }
  function returnToFlow() {
    const node = selected ? canvas?.querySelector<HTMLElement>('[data-block-id="' + CSS.escape(selected) + '"] button') : canvas;
    node?.focus({ preventScroll: true });
    node?.scrollIntoView({ block: 'center' });
  }
  function toggleFold(key: string) {
    folded = folded.includes(key) ? folded.filter((item) => item !== key) : [...folded, key];
  }
  function replace(next: Graph) {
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
  function add(item: Primitive, continuationPort?: string) {
    if (busy) return;
    const created = newBlock(item);
    const ports = registry ? portsFor(registry, created) : [];
    if (slotTarget(graph, slot) && ports.length > 1 && !continuationPort) {
      pendingInsert = item;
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
    if (graph.edges.some((edge) => edge.from === block?.id && !available.some((port) => port.id === edge.port))) {
      error = 'Sposta o rimuovi i blocchi dall’uscita che stai disattivando.';
      return;
    }
    replace({ ...graph, nodes: graph.nodes.map((item) => item.id === next.id ? next : item) });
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
      return;
    }
    const nodes = patch.id !== undefined && patch.id !== original.id ? graph.nodes.map((item) => {
      const params = { ...item.params };
      if (params.variable === original.id) params.variable = patch.id;
      if (conditionUses(params.condition, original.id)) params.condition = renameCondition(params.condition, original.id, patch.id!);
      return { ...item, params };
    }) : graph.nodes;
    if (patch.type) next.initial = ['rollResult', 'reference'].includes(patch.type) ? undefined : initialValue(patch.type);
    replace({ ...graph, nodes, variables: graph.variables.map((item, position) => position === index ? next : item) });
  }
  async function save(source = $state.snapshot((unsupported === undefined ? graph : unsupported)) as Graph, currentTitle = title.trim(), key = fingerprint) {
    if (documentId && revision && saved === key && !publishedVersion) return { id: documentId, revision };
    const value = await saveDraft<{ id: string; revision: string }>(campaignId, '/library', 'POST', program.membershipEpoch, {
      documentId, expectedRevision: revision, content: contentPayload({ ...blankContent(), title: currentTitle, kind: 'experience', experience: source }),
    });
    documentId = value.id;
    revision = value.revision;
    publishedVersion = undefined;
    saved = key;
    return value;
  }
  async function check() {
    const snapshot = $state.snapshot((unsupported === undefined ? graph : unsupported)) as Graph;
    const key = fingerprint;
    const result = await validateGraph(campaignId, snapshot);
    issues = result.issues;
    validated = key;
    if (issues.some((issue) => issue.severity !== 'warning')) {
      screen = 'build'; pane = 'validation'; void focusInspector();
      return false;
    }
    return true;
  }
  async function submit(action: 'save' | 'check' | 'simulate' | 'send') {
    if (busy || (action !== 'check' && !title.trim())) return;
    busy = true; error = ''; status = '';
    try {
      if (action === 'save') {
        await save(); status = 'Bozza salvata in Libreria.'; onUpdate();
      } else {
        if (action === 'check') pane = 'validation';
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
      if (action === 'send') onUpdate();
    } finally { busy = false; }
  }
</script>

{#snippet palette(registry: Registry, wide: boolean)}
          <header><p class="ne-kicker">{slotLabel}</p><h3>{wide ? 'Blocchi' : 'Aggiungi blocco'}</h3></header>
          {#if !structural}<p>Le connessioni richiedono la modalità avanzata.</p>
          {:else if pendingInsert}
            {@const pending = pendingInsert}
            <p>Scegli l’uscita su cui mantenere il seguito del percorso.</p>
            <div class="ne-port-pick">{#each portsFor(registry, newBlock(pending, 'preview')) as port (port.id)}<button type="button" onclick={() => add(pending, port.id)}>{port.label}<Icon name="chevron-right" size={17} /></button>{/each}</div>
            <button type="button" class="n-link" onclick={() => pendingInsert = undefined}>Torna ai blocchi</button>
          {:else}
            {#if slot && !slotTarget(graph, slot) && graph.nodes.some((node) => node.op === 'sync')}
              <label>Collega a un ricongiungimento<select value="" onchange={(event) => { if (event.currentTarget.value) join(event.currentTarget.value); event.currentTarget.value = ''; }}>
                <option value="">Scegli nel percorso</option>{#each graph.nodes.filter((node) => node.op === 'sync') as item (item.id)}<option value={item.id}>Ricongiungimento {graph.nodes.filter((node) => node.op === 'sync').indexOf(item) + 1}</option>{/each}
              </select></label>
            {/if}
            <label class="ne-search">Cerca blocco<input type="search" placeholder="Per nome o funzione…" bind:value={search} /></label>
            <div class="ne-palette">{#each registry.categories ?? [] as category (category.id)}
              {@const items = matching.filter((item) => item.category === category.id)}
              {#if items.length}<div class="ne-palette-group"><h4>{category.label}</h4>
                {#each items as item (item.id)}<button type="button" class="ne-palette-item" title={item.description} disabled={busy} data-category={item.category} onclick={() => add(item)}><span class="ne-block-glyph"><BlockIcon op={item.id} size={19} /></span><span><strong>{item.label}</strong><small>{item.description}</small></span><Icon name="plus" size={17} /></button>{/each}
              </div>{/if}
            {/each}{#if !matching.length}<p class="n-empty">Nessun blocco corrisponde alla ricerca.</p>{/if}</div>
          {/if}
{/snippet}

<section class="ne-editor" aria-label="Editor dell’esperienza" aria-busy={busy} data-pwa-update-blocked={dirty || busy ? '' : undefined}>
  <header class="ne-editor-header" bind:this={header} tabindex="-1">
    <div class="ne-editor-top"><button class="n-link" type="button" onclick={onBack}><Icon name="arrow-left" size={17} />Libreria</button>
      <span class="ne-draft-state" class:ne-unsaved={dirty}><span></span>{publishedVersion ? 'Revisione pubblicata' : dirty ? 'Modifiche da salvare' : documentId ? 'Bozza salvata' : 'Nuova esperienza'}</span>
    </div>
    <div class="ne-editor-main">
      <div class="ne-editor-name"><div class="ne-editor-emblem"><ListTree size={26} strokeWidth={1.5} aria-hidden="true" /></div><label>Esperienza interattiva<input aria-label="Titolo dell’esperienza" placeholder="Dai un titolo alla storia" maxlength="160" bind:value={title} disabled={busy} /></label></div>
      <div class="ne-editor-actions">
        <button type="button" disabled={busy || !title.trim()} onclick={() => submit('save')}>{publishedVersion ? 'Salva come bozza' : 'Salva bozza'}</button>
        <button type="button" class:ne-action-selected={screen === 'simulation'} disabled={busy || !registry} onclick={() => { screen = screen === 'simulation' ? 'build' : 'simulation'; error = ''; }}><Icon name="eye" size={17} />Simulazione</button>
        <button type="button" class="n-primary" disabled={busy || !registry} onclick={() => { screen = screen === 'send' ? 'build' : 'send'; error = ''; }}><Icon name="radio" size={17} />Prepara Diretta</button>
      </div>
    </div>
  </header>
  {#if error}<p class="ne-feedback campaign-problem" role="alert">{error}</p>{/if}
  {#if status}<p class="ne-feedback" role="status"><Icon name="check" size={16} />{status}</p>{/if}
  {#if !registry}
    <div class="ne-editor-waiting">{#if registryError}<p class="campaign-problem" role="alert">{registryError}</p><button type="button" onclick={() => reloadRegistry++}>Riprova</button>{:else}<p role="status">Apertura del registro dei blocchi…</p>{/if}</div>
  {:else if screen === 'send'}
    <div class="ne-launch">
      <header><span class="ne-block-glyph" data-category="control"><Icon name="radio" /></span><div><h3>Prepara la Diretta</h3><p>Scegli il pubblico e la notifica che accompagna le interazioni.</p></div></header>
      <fieldset disabled={busy} class="ne-launch-fields"><Audience people={program.recipients ?? []} bind:targets bind:all charactersOnly /><NoticeFields bind:value={notice} experience /></fieldset>
      <div class="n-actions"><button type="button" onclick={() => screen = 'build'}>Torna ai blocchi</button><button type="button" class="n-primary" disabled={busy || !title.trim() || !targets.length} onclick={() => submit('send')}>Avvia in Diretta{targets.length ? ` · ${targets.length}` : ''}</button></div>
    </div>
  {:else if screen === 'simulation'}
    <div class="ne-launch ne-simulation">
      <header><span class="ne-block-glyph" data-category="presentation"><Play size={20} aria-hidden="true" /></span><div><h3>Simulazione privata</h3><p>Prova i passaggi con giocatori virtuali. La Diretta della campagna resta disponibile al tavolo.</p></div></header>
      <div class="ne-simulation-actions"><label>Giocatori di prova<input type="number" min="1" max="8" step="1" bind:value={count} /></label>
        <button type="button" class="n-primary" disabled={busy || !title.trim() || !count || count < 1 || count > 8} onclick={() => submit('simulate')}>{simulationId ? 'Nuova prova' : 'Avvia la prova'}</button><button type="button" onclick={() => screen = 'build'}>Torna ai blocchi</button></div>
      {#if simulationId}{#if runs.some((item) => item.id === simulationId)}<RunMonitor {campaignId} epoch={program.membershipEpoch} {runs} {onUpdate} simulation focusId={simulationId} />{:else}<p role="status">Preparazione dell’anteprima…</p>{/if}{/if}
    </div>
  {:else}
    <div class="ne-editor-toolbar"><div class="ne-editor-tools"><button type="button" class="n-link" class:ne-action-selected={pane === 'palette'} disabled={!structural} onclick={() => target(slot, slotLabel)}><Icon name="plus" size={17} />Blocchi</button><button type="button" class="n-link" class:ne-action-selected={pane === 'variables'} onclick={() => { pane = 'variables'; void focusInspector(); }}><VariableIcon size={18} aria-hidden="true" />Variabili</button><button type="button" class="n-link" class:ne-action-selected={pane === 'validation'} disabled={busy} onclick={() => { void submit('check'); void focusInspector(); }}><Icon name="check" size={17} />Verifica{issues.length ? ` (${issues.length})` : ''}</button></div><small>{graph.nodes.length} {graph.nodes.length === 1 ? 'blocco' : 'blocchi'}</small></div>
    {#if placement && !dragging}<div class="ne-placement" role="status"><GitBranch size={19} aria-hidden="true" /><span>Scegli il punto in cui {placement.mode === 'move' ? 'spostare' : 'duplicare'} il blocco.</span><button type="button" onclick={() => placement = undefined}>Annulla</button></div>{/if}
    <div class="ne-editor-body">
      <section class="ne-desktop-palette" aria-label="Libreria dei blocchi" bind:this={desktopPalette} tabindex="-1">{@render palette(registry, true)}</section>
      <section class="ne-canvas" aria-label="Percorso dell’esperienza" bind:this={canvas} tabindex="-1">
        <header class="ne-canvas-heading"><div><GitBranch size={19} aria-hidden="true" /><h3>Percorso</h3></div>{#if folded.length}<button type="button" class="n-link" onclick={() => folded = []}>Espandi tutto</button>{/if}</header>
        {#if structural}
          {#if !graph.nodes.length}<div class="ne-empty-flow"><p>Da dove inizia la storia?</p>Inserisci il primo blocco per creare il percorso.</div>{/if}
          <BlockFlow {graph} {registry} people={program.recipients ?? []} {issues} {selected} focusSlot={pane === 'palette' ? slot : undefined} {placement} {dragging} onDrag={drag} onDragEnd={endDrag} isCollapsed={(key) => folded.includes(key)} onSelect={select} onCollapse={toggleFold} onInsert={target} />
        {:else}
          <div class="ne-graph-preserved"><h4>Connessioni del grafo</h4><p>{unsupported !== undefined ? 'Il formato della bozza è stato conservato. Verifica la definizione per consultare i dettagli.' : 'Questo percorso richiede una struttura avanzata. Puoi consultare i blocchi e verificare le connessioni.'}</p>
            <ul>{#each graph.nodes as item}<li data-block-id={item.id}><button class="n-link" type="button" onclick={() => select(item.id)}>{primitive(registry, item)?.label ?? item.op}</button><small>{graph.edges.filter((edge) => edge.from === item.id).map((edge) => edge.port + ' → ' + (primitive(registry!, graph.nodes.find((node) => node.id === edge.to) ?? item)?.label ?? edge.to)).join(' · ')}</small></li>{/each}</ul>
          </div>
        {/if}
      </section>
      <section class="ne-inspector" aria-label="Pannello di modifica" bind:this={inspector} tabindex="-1">
        <button type="button" class="n-link ne-return-flow" onclick={returnToFlow}><Icon name="arrow-left" size={17} />Torna al percorso</button>
        {#if pane === 'palette'}
          <div class="ne-responsive-palette">{@render palette(registry, false)}</div>
          <div class="ne-wide-context"><p class="ne-kicker">{slotLabel}</p><h3>Proprietà del blocco</h3><p>Scegli un blocco nel percorso per aprire le sue proprietà.</p></div>
        {:else if pane === 'block' && block}
          <header class="ne-inspector-block" data-category={definition?.category}><span class="ne-block-glyph"><BlockIcon op={block.op} /></span><div><p class="ne-kicker">Impostazioni del blocco</p><h3>{definition?.label ?? block.op}</h3></div></header>
          {#if definition}<p class="ne-inspector-description">{definition.description}</p>{/if}
          {#if currentIssues.length}<ul class="ne-block-errors">{#each currentIssues as issue}<li>{issue.message}</li>{/each}</ul>{/if}
          {#if definition && structural}<fieldset class="ne-parameter-fields" disabled={busy}>
              {#key block.id}<BlockParameters {campaignId} {graph} people={program.recipients ?? []} {block} description={definition} onChange={patch} />{/key}
            </fieldset>
            {#if converged}<p>Questo ricongiungimento è condiviso da più rami.</p>{:else}<div class="ne-block-actions">
              <button type="button" disabled={busy} onclick={() => action('duplicate')}>Duplica</button><button type="button" disabled={busy} onclick={() => action('move')}>Sposta</button>
              {#if continuation(block)}<button type="button" disabled={busy || !continuation(graph.nodes.find((item) => item.id === blockSlot(graph, block?.id ?? '')?.from))} onclick={() => reorder('up')}>Sali</button><button type="button" disabled={busy || !continuation(graph.nodes.find((item) => item.id === slotTarget(graph, { from: block?.id ?? '', port: 'next' })))} onclick={() => reorder('down')}>Scendi</button>{/if}
              <button type="button" class="ne-remove" disabled={busy} onclick={remove}>Rimuovi</button>
            </div>{/if}
          {/if}
        {:else if pane === 'variables'}
          <header><p class="ne-kicker">Logica del percorso</p><h3>Variabili</h3></header>
          <p>Conserva una scelta o un valore per il singolo giocatore o per il gruppo.</p>
          {#each graph.variables as item, index (index)}
            <fieldset class="ne-variable" disabled={!structural || busy}>
              <label>Nome<input maxlength="48" value={item.id} onchange={(event) => variable(index, { id: event.currentTarget.value.trim() })} /></label>
              <div class="ne-variable-fields"><label>Tipo<select aria-label="Tipo" value={item.type} disabled={used(item.id)} onchange={(event) => variable(index, { type: event.currentTarget.value as Variable['type'] })}>{#each Object.entries(labels).filter(([id]) => id !== 'choices' || item.type === 'choices') as [id, label]}<option value={id}>{label}</option>{/each}</select></label>
                <label>Ambito<select aria-label="Ambito" value={item.scope} disabled={used(item.id)} onchange={(event) => variable(index, { scope: event.currentTarget.value as Variable['scope'] })}>{#each Object.entries(scopeLabels) as [id, label]}<option value={id}>{label}</option>{/each}</select></label></div>
              <TypedValue {campaignId} label="Valore iniziale" type={item.type} value={item.initial} choices={choiceOptions(graph, item.id)} onChange={(value) => variable(index, { initial: value })} />
              <button type="button" class="n-link" disabled={used(item.id)} onclick={() => replace({ ...graph, variables: graph.variables.filter((_, position) => position !== index) })}><Icon name="x" size={16} />Rimuovi variabile</button>
            </fieldset>
          {/each}
          <button type="button" class="n-link" disabled={!structural || busy} onclick={addVariable}><Icon name="plus" size={17} />Aggiungi variabile</button>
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
