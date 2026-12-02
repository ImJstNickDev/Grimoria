<script lang="ts">
  import { onMount } from 'svelte';
  import EntryFacts from '../catalog/EntryFacts.svelte';
  import type { CatalogDetail } from '../catalog/api';
  import Icon from '../ui/Icon.svelte';
  import type { SheetReference } from './api';
  import { followViewport, overlayInset, visibleViewport } from './overlays/tooltip-position';
  import './focused-builder.css';

  let { pin, entry, failure, onClose, onRetry }: {
    pin: SheetReference;
    entry: CatalogDetail | null;
    failure: string;
    onClose: () => void;
    onRetry: () => void;
  } = $props();
  const uid = $props.id();
  let dialog: HTMLDialogElement;

  onMount(() => {
    const left = `max(${overlayInset}px, env(safe-area-inset-left, 0px))`;
    const right = `max(${overlayInset}px, env(safe-area-inset-right, 0px))`;
    const top = `max(${overlayInset}px, env(safe-area-inset-top, 0px))`;
    const bottom = `max(${overlayInset}px, env(safe-area-inset-bottom, 0px))`;
    function fit() {
      const viewport = visibleViewport();
      dialog.style.setProperty('--dialog-x', `calc(${viewport.left + viewport.width / 2}px + (${left} - ${right}) / 2)`);
      dialog.style.setProperty('--dialog-y', `calc(${viewport.top + viewport.height / 2}px + (${top} - ${bottom}) / 2)`);
      dialog.style.setProperty('--dialog-width', `max(0px, ${viewport.width}px - ${left} - ${right})`);
      dialog.style.setProperty('--dialog-height', `max(0px, ${viewport.height}px - ${top} - ${bottom})`);
    }
    fit();
    dialog.showModal();
    return followViewport(fit, false);
  });
</script>

<dialog class="builder-dialog builder-detail-dialog" aria-labelledby={uid + '-title'}
  aria-describedby={uid + '-source'} bind:this={dialog} onclose={onClose}>
  <header class="builder-detail-heading">
    <div>
      <h2 id={uid + '-title'}>{entry?.name ?? pin.name ?? 'Voce del Compendium'}</h2>
      <p id={uid + '-source'}>{entry?.sourceName ?? pin.sourceName ?? pin.packId} · {pin.packVersion} · Revisione {pin.revision}</p>
    </div>
    <button class="builder-details-button" type="button" onclick={() => dialog.close()}>Chiudi voce <Icon name="x" size={16} /></button>
  </header>
  <div class="builder-detail-body">
    {#if failure}
      <p class="campaign-problem" role="alert">{failure}</p>
      <button class="shell-button" type="button" onclick={onRetry}>Riprova</button>
    {:else if entry}
      {#if entry.description}<p class="builder-description reading-prose" lang={entry.language}>{entry.description}</p>{/if}
      <EntryFacts data={entry.data} language={entry.language} />
    {:else}
      <p class="campaign-muted" role="status">Caricamento della voce…</p>
    {/if}
  </div>
</dialog>
