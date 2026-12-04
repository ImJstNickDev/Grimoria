<script lang="ts">
  import TriangleAlert from '@lucide/svelte/icons/triangle-alert';
  import { type Block, type Primitive } from '../graph';
  import BlockIcon from '../BlockIcon.svelte';
  import { type CanvasRect, type CanvasTrace, type canvasPorts, canvasNodeDetails, nodeHeader, portHeight } from './canvas-model';

  let { block, definition, rectangle, ports, entry, selected, readonly, linkTarget, pending, problems, trace, onselect, oninput, onoutput }: {
    block: Block;
    definition?: Primitive;
    rectangle: CanvasRect;
    ports: ReturnType<typeof canvasPorts>;
    entry: boolean;
    selected: boolean;
    readonly: boolean;
    linkTarget?: 'available' | 'cycle';
    pending?: string;
    problems: string[];
    trace?: NonNullable<CanvasTrace['nodes']>[string];
    onselect: (event: MouseEvent) => void;
    oninput: () => void;
    onoutput: (port: string) => void;
  } = $props();

  const traceLabel = { active: 'In esecuzione', waiting: 'In attesa', visited: 'Eseguito', failed: 'Errore in prova' };
  const operation = $derived(definition?.label ?? block.op);
  const title = $derived(nodeTitle(block, operation));
  const detail = $derived(canvasNodeDetails(block));
  const accessibleName = $derived([title, title !== operation ? operation : '', detail].filter(Boolean).join(' · '));
  const inletLabel = $derived(linkTarget === 'cycle' ? `Ingresso · ${title} · Creerebbe un ciclo` : `Ingresso · ${title}`);
  function nodeTitle(block: Block, fallback: string) {
    const { title, document, durationMs, variable, event, condition } = block.params;
    if (typeof title === 'string' && title.trim()) return title;
    if (document && typeof document === 'object' && 'title' in document && typeof document.title === 'string' && document.title.trim()) return document.title;
    if (typeof durationMs === 'number') return `Attesa di ${durationMs / 1000} s`;
    if (typeof event === 'string' && event.trim()) return event;
    if (condition && typeof condition === 'object' && 'variable' in condition && typeof condition.variable === 'string' && condition.variable.trim()) return condition.variable;
    if (typeof variable === 'string' && variable.trim()) return variable;
    return fallback;
  }
</script>

<article class="canvas-node" class:canvas-node-selected={selected} class:canvas-node-problem={problems.length}
  class:canvas-node-linkable={linkTarget === 'available'} class:canvas-node-cycle={linkTarget === 'cycle'} data-node-id={block.id} data-block-id={block.id} data-category={definition?.category} data-trace={trace}
  style:left={rectangle.x + 'px'} style:top={rectangle.y + 'px'} style:width={rectangle.width + 'px'} style:height={rectangle.height + 'px'}
  style:--canvas-node-header={nodeHeader + 'px'} style:--canvas-port-height={portHeight + 'px'} aria-label={title}>
  {#if entry || trace}
    <div class="canvas-node-tags">{#if entry}<span class="canvas-node-entry">Inizio</span>{/if}{#if trace}<span class="canvas-node-trace">{traceLabel[trace]}</span>{/if}</div>
  {/if}
  <button type="button" class="canvas-node-heading" data-node-grip={block.id} onclick={onselect} aria-pressed={selected}
    aria-label={accessibleName} title={accessibleName}>
    <span class="canvas-node-icon"><BlockIcon op={block.op} size={19} /></span>
    <span class="canvas-node-name">
      {#if title !== operation}<small>{operation}</small>{/if}
      <strong>{title}</strong>
      {#if detail}<small class="canvas-node-detail">{detail}</small>{/if}
    </span>
    {#if problems.length}
      <span class="canvas-node-alert" aria-label="Da verificare" title={problems.join('\n')}><TriangleAlert size={16} aria-hidden="true" /></span>
    {/if}
  </button>
  <div class="canvas-node-ports">
    <button type="button" class="canvas-port canvas-port-input" data-inlet={block.id} disabled={readonly}
      aria-label={inletLabel} title={inletLabel} onclick={oninput}>
      <span class="canvas-port-pin"></span><span class="canvas-port-label">{linkTarget === 'cycle' ? 'Ciclo' : 'Ingresso'}</span>
    </button>
    <div class="canvas-node-outputs">
      {#each ports as port (port.id)}
        <button type="button" class="canvas-port canvas-port-output" class:canvas-port-obsolete={port.obsolete}
          class:canvas-port-attached={port.attached} class:canvas-port-pending={pending === port.id} data-outlet={port.id}
          aria-label={`${port.obsolete ? 'Uscita obsoleta' : 'Uscita'} · ${port.label} · ${title}`} title={port.obsolete ? `Uscita obsoleta · ${port.label}` : port.label}
          aria-pressed={pending === port.id} disabled={readonly} onclick={() => onoutput(port.id)}>
          <span class="canvas-port-label">{#if port.obsolete}<TriangleAlert size={12} aria-hidden="true" />{/if}{port.label}</span><span class="canvas-port-pin"></span>
        </button>
      {:else}
        <span class="canvas-node-no-outputs">Fine del percorso</span>
      {/each}
    </div>
  </div>
</article>
