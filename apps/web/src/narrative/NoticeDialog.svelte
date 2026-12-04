<script lang="ts">
  import { onMount, type Snippet } from 'svelte';
  import { getNarrativeDrafts } from './drafts';
  import { captureReturnPoint } from './return-point';
  import { campaignOverlays } from '../ui/overlay-session';
  import { tooltipCoordinator } from '../builder/overlays/tooltip-coordinator';
  let {
    full,
    title,
    children,
    onEscape,
  }: { full: boolean; title: string; children: Snippet; onEscape: () => void } = $props();
  let dialog: HTMLDialogElement;
  const uid = $props.id();
  const drafts = getNarrativeDrafts();
  onMount(() => {
    drafts.returnPoint ??= captureReturnPoint();
    // Native dialogs return focus to their openers through their existing close handlers.
    const closeNative = () => {
      tooltipCoordinator.dismissAll();
      document.querySelectorAll<HTMLDialogElement>('dialog[open]').forEach((node) => {
        if (node !== dialog) node.close();
      });
      document.querySelectorAll<HTMLElement>('[popover]:popover-open').forEach((node) => node.hidePopover());
      document
        .querySelectorAll<HTMLDetailsElement>(
          '.campaign-secondary-navigation[open],.workspace-nav-mobile[open],.chronicle footer details[open]',
        )
        .forEach((node) => {
          if (!node.closest('[data-narrative-form]')) node.open = false;
        });
    };
    const unregister = campaignOverlays.register(closeNative);
    campaignOverlays.closeTransientSurfaces();
    unregister();
    const origin = dialog.parentNode;
    document.body.append(dialog);
    dialog.showModal();
    return () => {
      dialog.close();
      origin?.appendChild(dialog);
    };
  });
</script>

<dialog
  bind:this={dialog}
  class="n-dialog narrative"
  class:n-full={full}
  aria-labelledby={uid}
  oncancel={(e) => {
    e.preventDefault();
    onEscape();
  }}
>
  <header class="n-dialog-heading"><h2 id={uid}>{title}</h2></header>
  {@render children()}
</dialog>
