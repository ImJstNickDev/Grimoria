<script lang="ts">
  import Icon from '../../src/ui/Icon.svelte';

  let { compact = false, down = false, oninspect }: {
    compact?: boolean;
    down?: boolean;
    oninspect: (title: string) => void;
  } = $props();

  const title = 'Raggio lunare';
  const id = $props.id();

  let hud = $state<HTMLDivElement>();
  let trigger = $state<HTMLButtonElement>();
  let hovered = $state(false);
  let focused = $state(false);
  let pinned = $state(false);
  let dismissed = $state(false);
  let pointerType = '';

  let open = $derived(!down && !dismissed && (hovered || focused || pinned));

  function dismiss() {
    pinned = false;
    dismissed = true;
  }

  function inspect() {
    trigger?.focus();
    dismiss();
    oninspect(title);
  }

  function activate(event: MouseEvent) {
    if (event.detail > 0 && pointerType === 'touch' && !pinned) {
      pinned = true;
      dismissed = false;
      return;
    }
    inspect();
  }

  function handleEscape(event: KeyboardEvent) {
    if (event.key !== 'Escape' || !open) return;
    event.preventDefault();
    if (hud?.contains(document.activeElement)) trigger?.focus();
    dismiss();
  }
</script>

<svelte:window
  onkeydown={handleEscape}
  onpointerdown={(event) => {
    if (open && event.target instanceof Node && !hud?.contains(event.target)) dismiss();
  }}
/>

{#if down}
  <p class="empty" class:compact>Effetti <span>Nessun effetto attivo</span></p>
{:else}
  <div
    class="hud"
    class:compact
    role="group"
    aria-label="Effetti attivi"
    bind:this={hud}
    onpointerenter={(event) => {
      if (event.pointerType === 'mouse') {
        hovered = true;
        dismissed = false;
      }
    }}
    onpointerleave={() => hovered = false}
    onfocusin={() => {
      focused = true;
      dismissed = false;
    }}
    onfocusout={(event) => {
      if (event.relatedTarget instanceof Node && hud?.contains(event.relatedTarget)) return;
      focused = false;
      if (!hovered) pinned = false;
    }}
  >
    <button
      class="effect"
      type="button"
      bind:this={trigger}
      aria-haspopup="dialog"
      aria-describedby={id}
      onpointerdown={(event) => pointerType = event.pointerType}
      onclick={activate}
    >
      <span class="glyph"><Icon name="concentration" size={18} /></span>
      <span class="text">
        <strong>{title}</strong>
        <span>Concentrazione</span>
      </span>
      <span class="advance"><Icon name="chevron-right" size={16} /></span>
    </button>

    <div class="preview" hidden={!open}>
      <div>
        <p id={id}>Un raggio di luce lunare infligge danni radiosi nell’area.</p>
        <button type="button" class="details shell-button shell-plain" aria-haspopup="dialog" onclick={inspect}>Dettagli <Icon name="chevron-right" size={16} /></button>
      </div>
    </div>
  </div>
{/if}

<style>
  .hud,
  .empty {
    grid-area: effects;
    min-inline-size: 0;
  }

  .hud {
    position: relative;
  }

  .effect {
    display: flex;
    width: fit-content;
    max-inline-size: 100%;
    min-block-size: var(--control-min);
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-1) var(--space-2);
    border: 1px solid color-mix(in srgb, var(--concentration) 36%, var(--border));
    border-radius: var(--radius-control);
    background: color-mix(in srgb, var(--concentration) 8%, var(--surface));
    color: var(--concentration);
    text-align: start;
  }

  .effect:is(:hover, :focus-visible) {
    background: color-mix(in srgb, var(--concentration) 16%, var(--surface));
    border-color: var(--concentration);
  }

  .glyph {
    display: grid;
    place-items: center;
    inline-size: var(--space-8);
    block-size: var(--space-8);
    flex: none;
    border: 1px solid color-mix(in srgb, var(--concentration) 30%, var(--border));
    border-radius: var(--radius-control);
  }

  .advance { display: grid; place-items: center; }

  .text {
    display: grid;
    align-content: center;
    flex: 1;
    min-width: 0;
    color: var(--muted);
    font: var(--caption-size)/var(--caption-line-height) var(--sans);
  }

  .text strong {
    color: var(--ink);
    font-weight: var(--weight-semibold);
  }

  .empty {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    column-gap: var(--space-2);
    min-block-size: var(--control-min);
    margin: 0;
    padding-inline: var(--space-2);
    color: var(--muted);
    font-size: var(--caption-size);
    border: 1px dashed var(--border);
    border-radius: var(--radius-control);
  }

  .empty span { color: var(--ink); }

  .preview {
    position: absolute;
    inset-block-start: 100%;
    inset-inline-end: 0;
    z-index: var(--layer-popover);
    width: min(100%, 22rem);
    padding-top: var(--space-1);
  }

  .preview > div {
    padding: var(--space-3);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-panel);
    color: var(--ink);
    background: var(--raised);
    box-shadow: var(--shadow);
  }

  .preview p {
    margin: 0 0 var(--space-1);
    font-size: var(--control-size);
  }

  .details.shell-button {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    min-block-size: var(--control-min);
    color: var(--accent);
  }

  .compact .glyph { border: 0; inline-size: var(--space-5); }

  @container companion (width < 36rem) {
    .compact .advance { display: none; }
    .compact .glyph { inline-size: var(--icon-sm); }
    .compact .effect { gap: var(--space-1); }
  }
</style>
