<script lang="ts">
  import ArrowRight from '@lucide/svelte/icons/arrow-right';
  import { tick, untrack } from 'svelte';
  import { type Block, type Edge, type Graph, type Registry, portsFor, primitive } from '../graph';

  let { graph, registry, index, readonly, bad, onselect, onrepair, onremove, onclose }: {
    graph: Graph;
    registry: Registry;
    index: number | undefined;
    readonly: boolean;
    bad: (index: number) => boolean;
    onselect: (index: number | undefined) => void;
    onrepair: (index: number, edge: Edge) => void;
    onremove: (index: number) => void;
    onclose: () => void;
  } = $props();

  let panel = $state<HTMLElement>();
  let source = $state('');
  let target = $state('');
  let port = $state('');
  const current = $derived(index === undefined ? undefined : graph.edges[index]);
  const nodes = $derived(new Map(graph.nodes.map((node) => [node.id, node])));
  const outlets = $derived(nodes.has(source) ? portsFor(registry, nodes.get(source)!) : []);
  $effect(() => {
    const edge = current;
    if (edge) untrack(() => {
      source = nodes.has(edge.from) ? edge.from : '';
      target = nodes.has(edge.to) ? edge.to : '';
      port = outlets.some(({ id }) => id === edge.port) ? edge.port : '';
    });
  });
  $effect(() => {
    if (panel) void tick().then(() => (panel?.querySelector<HTMLElement>('select') ?? panel?.querySelector<HTMLElement>('button'))?.focus());
  });

  function label(block: Block) {
    return typeof block.params.title === 'string' && block.params.title.trim() ? block.params.title : primitive(registry, block)?.label ?? block.op;
  }
  const labels = $derived.by(() => {
    const names = new Map([...nodes].map(([id, node]) => [id, label(node)]));
    const duplicates = new Map<string, number>();
    for (const name of names.values()) duplicates.set(name, (duplicates.get(name) ?? 0) + 1);
    return new Map([...names].map(([id, name]) => [id, duplicates.get(name)! > 1 ? `${name} · ${id.slice(0, 8)}` : name]));
  });
  function nodeLabel(id: string) {
    return labels.get(id) ?? `Nodo mancante (${id})`;
  }
  function portLabel(edge: Edge) {
    const node = nodes.get(edge.from);
    return (node && portsFor(registry, node).find(({ id }) => id === edge.port)?.label) ?? edge.port;
  }
</script>

<div bind:this={panel} class="canvas-popover canvas-link-panel" role="dialog" aria-label="Collegamenti">
  <div class="canvas-popover-heading">
    <strong>Collegamenti</strong>
    <button class="canvas-close" aria-label="Chiudi collegamenti" type="button" onclick={onclose}>×</button>
  </div>
  {#if !graph.edges.length}
    <p>Nessun collegamento.</p>
  {:else}
    <label class="canvas-field">
      <span>Collegamento</span>
      <select value={index ?? ''} onchange={(event) => onselect(event.currentTarget.value === '' ? undefined : Number(event.currentTarget.value))}>
        <option value="">Scegli un collegamento</option>
        {#each graph.edges as edge, edgeIndex}
          <option value={edgeIndex}>{bad(edgeIndex) ? 'Da riparare · ' : ''}{nodeLabel(edge.from)} · {portLabel(edge)} → {nodeLabel(edge.to)}</option>
        {/each}
      </select>
    </label>
    {#if current && !readonly && index !== undefined}
      <form class="canvas-link-form" onsubmit={(event) => {
        event.preventDefault();
        if (index !== undefined) onrepair(index, { from: source, port, to: target });
      }}>
        <label class="canvas-field">
          <span>Nodo di partenza</span>
          <select bind:value={source} onchange={(event) => {
            const block = nodes.get(event.currentTarget.value);
            const available = block ? portsFor(registry, block) : [];
            port = available.length === 1 ? available[0].id : '';
          }}>
            <option value="">Scegli il nodo</option>
            {#each nodes.values() as node (node.id)}<option value={node.id}>{nodeLabel(node.id)}</option>{/each}
          </select>
        </label>
        <label class="canvas-field">
          <span>Uscita</span>
          <select bind:value={port}>
            <option value="">Scegli l’uscita</option>
            {#each outlets as outlet (outlet.id)}<option value={outlet.id}>{outlet.label}</option>{/each}
          </select>
        </label>
        <label class="canvas-field">
          <span>Nodo di arrivo</span>
          <select bind:value={target}>
            <option value="">Scegli il nodo</option>
            {#each nodes.values() as node (node.id)}<option value={node.id}>{nodeLabel(node.id)}</option>{/each}
          </select>
        </label>
        <div class="canvas-popover-actions">
          <button type="button" class="shell-button canvas-danger" onclick={() => { if (index !== undefined) onremove(index); }}>Rimuovi</button>
          <button type="submit" class="shell-button shell-primary" disabled={!source || !port || !target}>Ricollega</button>
        </div>
      </form>
    {:else if current}
      <p class="canvas-link-description">{nodeLabel(current.from)} · {portLabel(current)} <ArrowRight size={14} aria-hidden="true" /> {nodeLabel(current.to)}</p>
    {/if}
  {/if}
</div>
