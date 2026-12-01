<script lang="ts">
  import { untrack, type Snippet } from 'svelte';
  import { tooltipCoordinator } from './tooltip-coordinator';
  import { followViewport, overlayInset, placeTooltip, visibleViewport } from './tooltip-position';

  type Trigger = {
    'aria-describedby': string | undefined;
    onfocus: (event: FocusEvent) => void;
    onblur: () => void;
    onpointerenter: (event: PointerEvent) => void;
    onpointerleave: () => void;
    onclick?: (event: MouseEvent) => void;
  };

  let { text, children, touch = false, preview = false, disabled = false, media, onShow, id, anchor, delay = 0 }: {
    text: string;
    children: Snippet<[Trigger]>;
    touch?: boolean;
    preview?: boolean;
    disabled?: boolean;
    media?: Snippet;
    onShow?: () => void;
    id?: string;
    anchor?: HTMLElement | null;
    delay?: number;
  } = $props();

  type Interaction = { order: number; at: number };
  const uid = $props.id();
  const key = Symbol();
  let active = $state(false);
  let triggerElement = $state<HTMLElement>();
  let surface = $state<HTMLElement>();
  let focused = $state<Interaction>();
  let hovered = $state<Interaction>();
  let pinned = $state<Interaction>();
  let leaveTimer: ReturnType<typeof setTimeout>;
  const description = $derived(text.trim());
  const hasDescription = $derived(Boolean(description));
  const descriptionId = $derived(id ?? uid);
  const visible = $derived(active && !disabled && hasDescription);

  function setActive(value: boolean) {
    active = value;
  }

  function intent() {
    return { order: tooltipCoordinator.nextOrder(), at: performance.now() };
  }

  function focus(event: FocusEvent) {
    if (disabled || !(event.currentTarget instanceof HTMLElement) || !(event.target instanceof HTMLElement)) return;
    if (!event.target.matches(':focus-visible')) return;
    triggerElement = event.currentTarget;
    focused = intent();
  }

  function blur() {
    focused = undefined;
    pinned = undefined;
  }

  function enter(event: PointerEvent) {
    if (disabled || event.pointerType === 'touch' || !(event.currentTarget instanceof HTMLElement)) return;
    clearTimeout(leaveTimer);
    triggerElement = event.currentTarget;
    hovered = intent();
  }

  function leave() {
    clearTimeout(leaveTimer);
    if (!visible) {
      hovered = undefined;
      return;
    }
    leaveTimer = setTimeout(() => { hovered = undefined; }, 120);
  }

  function dismiss() {
    clearTimeout(leaveTimer);
    hovered = undefined;
    focused = undefined;
    pinned = undefined;
  }

  function toggle(event: MouseEvent) {
    if (disabled || !(event.currentTarget instanceof HTMLElement)) return;
    if (pinned) {
      dismiss();
      return;
    }
    triggerElement = event.currentTarget;
    pinned = intent();
  }

  function ignore() {}

  export function activeBounds() {
    if (visible && surface?.matches(':popover-open') && surface.style.visibility === 'visible') {
      return surface.getBoundingClientRect();
    }
  }

  $effect(() => {
    const element = anchor;
    if (!element) return;
    element.addEventListener('focusin', focus);
    element.addEventListener('focusout', blur);
    element.addEventListener('pointerenter', enter);
    element.addEventListener('pointerleave', leave);
    return () => {
      element.removeEventListener('focusin', focus);
      element.removeEventListener('focusout', blur);
      element.removeEventListener('pointerenter', enter);
      element.removeEventListener('pointerleave', leave);
      dismiss();
    };
  });

  $effect(() => {
    if (disabled) dismiss();
  });

  $effect(() => {
    const inputs = [focused, hovered].filter((input) => input !== undefined);
    const touchOrder = pinned?.order ?? 0;
    const wait = delay;
    if (disabled || !hasDescription || (!inputs.length && !touchOrder)) return;

    let timer: ReturnType<typeof setTimeout>;
    function register() {
      let order = touchOrder;
      let next = Infinity;
      const now = performance.now();
      for (const input of inputs) {
        const remaining = input.at + wait - now;
        if (remaining <= 0) order = Math.max(input.order, order);
        else next = Math.min(next, remaining);
      }
      tooltipCoordinator.offer(key, { order, ready: order > 0, dismiss, setActive });
      if (Number.isFinite(next)) timer = setTimeout(register, next);
    }

    register();
    return () => {
      clearTimeout(timer);
      tooltipCoordinator.withdraw(key);
    };
  });

  $effect(() => {
    const trigger = triggerElement;
    const tooltip = surface;
    if (!visible || !trigger || !tooltip) return;

    let announced = false;
    let pointerOverHint = false;
    let hintBounds: Pick<DOMRect, 'left' | 'right' | 'top' | 'bottom'> | undefined;

    const releaseDetachedHover = () => {
      if (pointerOverHint && !trigger.matches(':hover')) {
        clearTimeout(leaveTimer);
        hovered = undefined;
      }
      pointerOverHint = false;
    };

    const update = () => {
      const viewport = visibleViewport();
      tooltip.style.setProperty('--tooltip-width', `${Math.max(0, viewport.width - overlayInset * 2)}px`);
      tooltip.style.setProperty('--tooltip-height', `${Math.max(0, viewport.height - overlayInset * 2)}px`);
      const size = {
        width: tooltip.offsetWidth,
        height: tooltip.offsetHeight,
      };
      const placement = placeTooltip(trigger.getBoundingClientRect(), size, viewport);
      tooltip.style.visibility = placement ? 'visible' : 'hidden';
      if (!placement) {
        hintBounds = undefined;
        releaseDetachedHover();
        return;
      }
      tooltip.style.left = `${placement.left}px`;
      tooltip.style.top = `${placement.top}px`;
      tooltip.style.setProperty('--tooltip-origin', `${placement.origin}px`);
      tooltip.dataset.side = placement.side;
      // Include the gap toward the trigger so the hint stays readable on hover.
      hintBounds = {
        left: placement.left,
        right: placement.left + size.width,
        top: placement.top - (placement.side === 'below' ? overlayInset : 0),
        bottom: placement.top + size.height + (placement.side === 'above' ? overlayInset : 0),
      };
      if (!announced) {
        announced = true;
        untrack(() => onShow?.());
      }
    };

    const escape = (event: KeyboardEvent) => {
      if (event.key === 'Escape' && tooltip.style.visibility === 'visible') {
        event.preventDefault();
        event.stopPropagation();
        tooltipCoordinator.dismissAll();
      }
    };

    const outside = (event: PointerEvent) => {
      if (event.target instanceof Node && !trigger.contains(event.target)) {
        tooltipCoordinator.dismissAll();
      }
    };

    const followPointer = (event: PointerEvent) => {
      if (event.pointerType === 'touch' || !hovered) return;
      const bounds = hintBounds;
      const overHint = bounds !== undefined && event.clientX >= bounds.left && event.clientX <= bounds.right
        && event.clientY >= bounds.top && event.clientY <= bounds.bottom;
      if (overHint) clearTimeout(leaveTimer);
      else if (pointerOverHint && event.target instanceof Node && !trigger.contains(event.target)) leave();
      pointerOverHint = overHint;
    };

    const pointerExit = (event: PointerEvent) => {
      if (!event.relatedTarget && pointerOverHint) {
        pointerOverHint = false;
        leave();
      }
    };

    tooltip.showPopover();
    update();
    const stopViewport = followViewport(update, true);
    const resize = new ResizeObserver(update);
    resize.observe(trigger);
    resize.observe(tooltip);
    window.addEventListener('keydown', escape, true);
    window.addEventListener('pointerdown', outside, true);
    window.addEventListener('pointermove', followPointer, true);
    window.addEventListener('pointerout', pointerExit, true);
    return () => {
      releaseDetachedHover();
      tooltip.hidePopover();
      stopViewport();
      resize.disconnect();
      window.removeEventListener('keydown', escape, true);
      window.removeEventListener('pointerdown', outside, true);
      window.removeEventListener('pointermove', followPointer, true);
      window.removeEventListener('pointerout', pointerExit, true);
    };
  });

  $effect(() => () => clearTimeout(leaveTimer));
</script>

{@render children({
  'aria-describedby': hasDescription ? descriptionId : undefined,
  onfocus: anchor ? ignore : focus,
  onblur: anchor ? ignore : blur,
  onpointerenter: anchor ? ignore : enter,
  onpointerleave: anchor ? ignore : leave,
  ...(touch ? { onclick: toggle } : {}),
})}

{#if visible}
  <div
    id={descriptionId}
    role="tooltip"
    popover="manual"
    class="builder-tooltip"
    class:builder-tooltip-preview={preview}
    bind:this={surface}
  >
    <div class="builder-tooltip-content">
      {#if media}<div class="builder-tooltip-media">{@render media()}</div>{/if}
      <div class="builder-tooltip-text">{description}</div>
    </div>
  </div>
{:else if hasDescription}
  <span id={descriptionId} hidden>{description}</span>
{/if}
