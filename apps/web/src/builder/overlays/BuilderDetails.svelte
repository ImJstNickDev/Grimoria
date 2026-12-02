<script lang="ts">
  import { tick, type Snippet } from 'svelte';
  import Icon from '../../ui/Icon.svelte';
  import BuilderTooltip from './BuilderTooltip.svelte';
  import { tooltipCoordinator } from './tooltip-coordinator';
  import { followViewport, overlayInset, visibleViewport } from './tooltip-position';

  let { title, subtitle, preview, label = 'Dettagli', accessibleLabel, buttonClass, children, anchor, previewId, previewDelay, previewMedia, onPreview, onOpen, onClose }: {
    title: string;
    subtitle?: string;
    preview?: string;
    label?: string;
    accessibleLabel?: string;
    buttonClass?: string;
    children: Snippet;
    anchor?: HTMLElement | null | ((opener: HTMLButtonElement) => HTMLElement | null);
    previewId?: string;
    previewDelay?: number;
    previewMedia?: Snippet;
    onPreview?: () => void;
    onOpen?: () => void;
    onClose?: () => void;
  } = $props();

  const id = $props.id();
  let dialog = $state<HTMLDialogElement>();
  let opener = $state<HTMLButtonElement>();
  let tooltip: ReturnType<typeof BuilderTooltip>;
  const previewAnchor = $derived(typeof anchor === 'function' ? opener && anchor(opener) : anchor);
  let open = $state(false);
  let pointerOnBackdrop = false;

  function fitViewport(panel: HTMLDialogElement) {
    const viewport = visibleViewport();
    panel.style.setProperty('--dialog-x', `${viewport.left + viewport.width / 2}px`);
    panel.style.setProperty('--dialog-y', `${viewport.top + viewport.height / 2}px`);
    panel.style.setProperty('--dialog-width', `${Math.max(0, viewport.width - overlayInset * 2)}px`);
    panel.style.setProperty('--dialog-height', `${Math.max(0, viewport.height - overlayInset * 2)}px`);
  }

  async function show() {
    if (open) return;
    const origin = tooltip?.activeBounds();
    tooltipCoordinator.dismissAll();
    open = true;
    await tick();
    if (!dialog?.isConnected) return;
    fitViewport(dialog);
    dialog.showModal();
    if (origin) {
      const panel = dialog.getBoundingClientRect();
      const x = Math.max(12, Math.min(panel.width - 12, origin.x + origin.width / 2 - panel.x));
      const y = Math.max(12, Math.min(panel.height - 12, origin.y + origin.height / 2 - panel.y));
      dialog.style.setProperty('--dialog-origin', `${x}px ${y}px`);
    }
    onOpen?.();
  }

  function close() {
    open = false;
    pointerOnBackdrop = false;
    opener?.focus({ preventScroll: true });
    onClose?.();
  }

  function onBackdrop(event: MouseEvent) {
    if (!dialog || event.target !== dialog) return false;
    const { left, right, top, bottom } = dialog.getBoundingClientRect();
    return event.clientX < left || event.clientX > right || event.clientY < top || event.clientY > bottom;
  }

  $effect(() => {
    const panel = dialog;
    if (panel) return followViewport(() => fitViewport(panel), false);
  });
</script>

<BuilderTooltip bind:this={tooltip} text={preview ?? ''} disabled={open} preview media={previewMedia} onShow={onPreview}
  anchor={previewAnchor} id={previewId} delay={previewDelay}>
  {#snippet children(trigger)}
    <button
      {...trigger}
      bind:this={opener}
      type="button"
      class={['builder-details-trigger', buttonClass]}
      aria-label={accessibleLabel ?? `${label} di ${title}`}
      aria-haspopup="dialog"
      onclick={show}
    >{label}</button>
  {/snippet}
</BuilderTooltip>

{#if open}
  <!-- Native dialog handles keyboard dismissal and keeps focus inside while open. -->
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <dialog
    class="builder-dialog builder-detail-dialog"
    aria-labelledby={`${id}-title`}
    aria-describedby={subtitle ? `${id}-subtitle` : undefined}
    bind:this={dialog}
    onclose={close}
    onpointerdown={(event) => { pointerOnBackdrop = onBackdrop(event); }}
    onclick={(event) => {
      if (pointerOnBackdrop && onBackdrop(event)) dialog?.close();
      pointerOnBackdrop = false;
    }}
  >
    <header class="builder-detail-heading">
      <div>
        <h2 id={`${id}-title`}>{title}</h2>
        {#if subtitle}<p id={`${id}-subtitle`}>{subtitle}</p>{/if}
      </div>
      <button class="builder-details-button" type="button" onclick={() => dialog?.close()}>Chiudi <Icon name="x" size={16} /></button>
    </header>
    <div class="builder-detail-body">{@render children()}</div>
  </dialog>
{/if}
