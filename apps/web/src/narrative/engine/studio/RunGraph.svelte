<script lang="ts">
  import { tick, untrack } from 'svelte';
  import { read, message } from '../../api';
  import type { Run } from '../engine-api';
  import type { Registry } from '../graph';
  import { blankLayout, type CanvasTrace } from './canvas-model';
  import NodeCanvas from './NodeCanvas.svelte';
  let { campaignId, run }: { campaignId: string; run: Run } = $props();
  let registry = $state.raw<Registry>(), detail = $state.raw<Run>(), problem = $state('');
  let actor = $state(''), selected = $state(''), attempt = $state(0);
  let canvas = $state<ReturnType<typeof NodeCanvas>>();
  let layout = $state.raw(blankLayout());
  $effect(() => {
    const id = run.id, revision = run.revision;
    const ctl = new AbortController();
    void attempt;
    problem = '';
    if (untrack(() => detail?.id) !== id) { detail = undefined; actor = ''; selected = ''; layout = blankLayout(); }
    Promise.all([untrack(() => registry) ?? read<Registry>(campaignId, '/engine/registry', ctl.signal), read<Run>(campaignId, '/engine/runs/' + encodeURIComponent(id), ctl.signal)])
      .then(([source, result]) => {
        if (!ctl.signal.aborted && result.id === id && result.revision >= revision) { registry = source; detail = result; }
      }).catch(e => { if (!ctl.signal.aborted) problem = message(e); });
    return () => ctl.abort();
  });
  const pointOfView = $derived(detail?.participants?.find(person => person.participantId === actor));
  const paths = $derived(detail?.paths?.filter(p => !actor || p.participants.includes(actor)) ?? []);
  const trace = $derived.by(() => {
    const nodes: NonNullable<CanvasTrace['nodes']> = {};
    const edges = new Map<string, NonNullable<CanvasTrace['edges']>[number]>();
    for (const [id, route] of Object.entries(detail?.trace?.participants ?? {})) {
      if (actor && id !== actor) continue;
      for (const node of route.completedNodes) nodes[node] = 'visited';
      for (const edge of route.traversedEdges) edges.set(JSON.stringify(edge), edge);
    }
    for (const p of paths) {
      if (p.waiting === 'ended') continue;
      nodes[p.nodeId] = p.error || detail?.status === 'failed' ? 'failed' : p.waiting && p.waiting !== 'ready' ? 'waiting' : 'active';
    }
    return {nodes, edges:[...edges.values()]};
  });
  function focus(id: string) { selected = id; tick().then(() => canvas?.centerNode(id)); }
  function display(value: unknown): string {
    if (typeof value === 'boolean') return value ? 'Sì' : 'No';
    if (Array.isArray(value)) return value.map(display).join(', ');
    if (value && typeof value === 'object') {
      if ('total' in value) return 'Totale ' + display(value.total);
      return Object.values(value).map(display).join(' · ');
    }
    return String(value ?? 'Senza valore');
  }
  const waits: Record<string,string> = {dm:'Conferma del Dungeon Master',prompt:'Risposta',roll:'Tiro fisico',reveal:'Rivelazione',sync:'Ricongiungimento',condition:'Condizione',duration:'Timer',event:'Segnale',sequence:'Conclusione della presentazione',effect:'Applicazione della conseguenza',ready:'In corso',ended:'Concluso'};
</script>
<div class="ns-debug">
  {#if problem}<p role="alert">{problem} <button type="button" onclick={() => attempt++}>Riprova</button></p>{/if}
  {#if detail?.graph && registry}
    <label>Percorso da osservare<select bind:value={actor}><option value="">Tutti i partecipanti</option>{#each detail.recipients ?? [] as person}<option value={person.participantId}>{person.name}</option>{/each}</select></label>
    <NodeCanvas bind:this={canvas} graph={detail.graph} {registry} {layout} {trace} {selected} issues={[]} readonly onselect={(id) => selected = id} onlayout={(next) => layout = next} onchange={() => {}} onadd={() => {}}/>
    <div class="ns-debug-waits">{#each paths as path}<button type="button" onclick={() => focus(path.nodeId)}>{path.title ?? waits[String(path.waiting)] ?? 'Passaggio'} · {path.participants.length}</button>{/each}</div>
    {#if detail.trace?.partial}<p>La traccia disponibile copre solo una parte del percorso.</p>{/if}
    {#if pointOfView || Object.keys(detail.variables?.group ?? {}).length}
      <details><summary>Variabili e risposte</summary><dl>
        {#each Object.entries(detail.variables?.group ?? {}) as [id,value]}<dt>{id} · Gruppo</dt><dd>{display(value)}</dd>{/each}
        {#each Object.entries(pointOfView?.variables ?? {}) as [id,value]}<dt>{id}</dt><dd>{display(value)}</dd>{/each}
        {#each pointOfView?.view.responses ?? [] as receipt}<dt>{receipt.title}</dt><dd>{display(receipt.correctedResponse ?? receipt.response)}</dd>{/each}
      </dl></details>
    {/if}
  {:else if !problem}<p role="status">Apertura del grafo dell’esecuzione…</p>{/if}
</div>
