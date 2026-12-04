<script lang="ts">
  import GripVertical from '@lucide/svelte/icons/grip-vertical';
  import Icon from '../../ui/Icon.svelte';
  import { abilityLabels, skillLabels } from '../../builder/labels';
  import BlockIcon from './BlockIcon.svelte';
  import { type Block, type Graph, type Registry, type Slot, portsFor, primitive, slotTarget } from './graph';
  import type { Person } from '../model';
  import type { GraphIssue } from './engine-api';
  let { graph, registry, people, issues, selected, focusSlot, placement, dragging, isCollapsed, onSelect, onCollapse, onInsert, onDrag, onDragEnd }: {
    graph: Graph; registry: Registry; people: Person[]; issues: GraphIssue[]; selected?: string; focusSlot?: Slot;
    placement?: { id: string; label: string }; dragging?: boolean; isCollapsed: (key: string) => boolean;
    onSelect: (id: string) => void; onCollapse: (key: string) => void; onInsert: (slot: Slot, label: string) => void; onDrag: (event: DragEvent, id: string) => void; onDragEnd: () => void;
  } = $props();
  const nodes = $derived(new Map(graph.nodes.map((block) => [block.id, block])));
  function summary(block: Block) {
    const { title, document, durationMs, event, variable, condition, dc, kind, stat, dcVisibility, characters } = block.params;
    if (block.op === 'audience' && Array.isArray(characters) && characters.length) {
      const names = people.filter((person) => characters.includes(person.characterId)).map((person) => person.name);
      if (!names.length) return 'Personaggi selezionati da verificare';
      return names.slice(0, 3).join(' · ') + (characters.length > names.slice(0, 3).length ? ` · +${characters.length - names.slice(0, 3).length}` : '');
    }
    if (block.op === 'roll' && typeof dc === 'number') {
      const skill = skillLabels.find(([id]) => id === stat)?.[2] ?? abilityLabels[stat as keyof typeof abilityLabels];
      return [title, skill, 'CD ' + dc + (dcVisibility === 'public' ? '' : ' riservata')].filter(Boolean).join(' · ');
    }
    if (condition && typeof condition === 'object' && 'variable' in condition && condition.variable) {
      const operators = { eq: 'è uguale a', ne: 'è diverso da', lt: 'è minore di', lte: 'è al massimo', gt: 'è maggiore di', gte: 'è almeno', contains: 'contiene', in: 'è in', exists: 'ha un valore', missing: 'è senza valore' };
      const operator = 'operator' in condition ? operators[condition.operator as keyof typeof operators] : '';
      const value = 'value' in condition && ['string', 'number', 'boolean'].includes(typeof condition.value) ? String(condition.value) : '';
      return [condition.variable, operator, value].filter(Boolean).join(' ');
    }
    if (condition && typeof condition === 'object' && 'conditions' in condition && Array.isArray(condition.conditions)) return (('operator' in condition && condition.operator === 'or') ? 'Almeno una vera' : 'Tutte vere') + ` · ${condition.conditions.length} condizioni`;
    if (block.op === 'prompt' && typeof kind === 'string') return typeof title === 'string' && title.trim() ? title : '';
    if (block.op === 'sync') return 'Riunisce i rami collegati';
    if (typeof title === 'string' && title.trim()) return title;
    if (document && typeof document === 'object' && 'title' in document && typeof document.title === 'string') return document.title;
    if (block.op === 'publish' && block.params.documentId) return 'Contenuto della Libreria';
    if (typeof event === 'string') return event;
    if (typeof durationMs === 'number') return `${durationMs / 1000} s`;
    if (typeof variable === 'string') return variable;
    return '';
  }
  function same(a: Slot | undefined, b: Slot) {
    return a === b || (a && b && a.from === b.from && a.port === b.port);
  }
</script>

{#snippet insertion(slot: Slot, label: string, occupied: boolean)}
  <button type="button" class="ne-insertion" class:ne-insertion-empty={!occupied} class:ne-insertion-active={same(focusSlot, slot) || !!placement} aria-label={(placement?.label ?? 'Aggiungi blocco') + ' · ' + label}
    ondragover={(event) => { if (dragging) { event.preventDefault(); if (event.dataTransfer) event.dataTransfer.dropEffect = 'move'; } }}
    ondrop={(event) => { if (dragging) { event.preventDefault(); onInsert(slot, label); onDragEnd(); } }}
    onclick={() => onInsert(slot, label)}>
    <span><Icon name="plus" size={15} /></span>{#if !occupied || placement}<span>{placement?.label ?? 'Aggiungi blocco'}</span>{/if}
  </button>
{/snippet}

{#snippet lane(slot: Slot, depth: number, label: string)}
  {@const id = slotTarget(graph, slot)}
  {@const block = id ? nodes.get(id) : undefined}
  {@render insertion(slot, label, !!block)}
  {@const incoming = block?.op === 'sync' ? graph.edges.find((edge) => edge.to === block.id) : undefined}
  {#if block && slot && incoming && (incoming.from !== slot.from || incoming.port !== slot.port)}
    <button class="n-link ne-sync-alias" type="button" onclick={() => onSelect(block.id)}><BlockIcon op="sync" size={17} />Raggiunge il ricongiungimento</button>
  {:else if block}
    {@const definition = primitive(registry, block)!}
    {@const ports = portsFor(registry, block)}
    {@const children = graph.edges.filter((edge) => edge.from === block.id)}
    {@const problem = issues.some((item) => item.nodeId === block.id)}
    {@const incomplete = definition.parameters.some((parameter) => parameter.required && (block.params[parameter.id] === undefined || block.params[parameter.id] === '' || (parameter.type === 'characters' && Array.isArray(block.params[parameter.id]) && !(block.params[parameter.id] as unknown[]).length))) || (block.op === 'publish' && !block.params.document && !block.params.documentId)}
    <div class="ne-flow-item">
      <div class="ne-block" class:ne-current-block={selected === block.id} class:ne-problem-block={problem} data-category={definition.category} data-block-id={block.id}>
        {#if graph.edges.filter((edge) => edge.to === block.id).length <= 1}<span class="ne-drag-grip" draggable="true" ondragstart={(event) => onDrag(event, block.id)} ondragend={onDragEnd} aria-hidden="true"><GripVertical size={17} strokeWidth={1.7} /></span>{/if}
        <button type="button" class="ne-block-select" aria-pressed={selected === block.id} onclick={() => onSelect(block.id)}>
          <span class="ne-block-glyph"><BlockIcon op={block.op} /></span>
          <span class="ne-block-title"><small>{definition.label}</small>{#if summary(block)}<strong>{summary(block)}</strong>{:else}{#if incomplete}<span>Da configurare</span>{/if}{/if}</span>
          {#if problem || incomplete}<span class="ne-block-issue" class:ne-block-incomplete={!problem} title={problem ? 'Da verificare' : 'Configurazione incompleta'}><Icon name="info" size={17} /></span>{/if}
        </button>
        {#if ports.length > 1}
          <button type="button" class="ne-collapse" aria-expanded={!isCollapsed(block.id)} aria-label={isCollapsed(block.id) ? 'Espandi diramazioni' : 'Comprimi diramazioni'} onclick={() => onCollapse(block.id)}><Icon name="chevron-right" size={18} /></button>
        {/if}
      </div>
      {#if ports.length === 1 && ports[0].id === 'next'}
        {@render lane({ from: block.id, port: 'next' }, depth, 'Dopo ' + (summary(block) || definition.label))}
      {:else if ports.length && !isCollapsed(block.id)}
        <div class="ne-lanes" class:ne-deep={depth >= 3}>
          {#each ports as port (port.id)}
            {@const key = block.id + '/' + port.id}
            {@const branch = { from: block.id, port: port.id }}
            <div class="ne-lane" data-port={port.id}>
              <button type="button" class="ne-lane-heading" aria-expanded={!isCollapsed(key)} onclick={() => onCollapse(key)}><Icon name="chevron-right" size={15} /><span>{port.label}</span></button>
              {#if !isCollapsed(key)}{@render lane(branch, depth + 1, port.label)}{/if}
            </div>
          {/each}
        </div>
      {:else if children.length && isCollapsed(block.id)}
        <p class="ne-folded">{children.length} {children.length === 1 ? 'diramazione' : 'diramazioni'}</p>
      {/if}
    </div>
  {/if}
{/snippet}

<div class="ne-flow">
  <div class="ne-entry"><span></span>Inizio dell’esperienza</div>
  {@render lane(null, 0, 'Inizio dell’esperienza')}
</div>
