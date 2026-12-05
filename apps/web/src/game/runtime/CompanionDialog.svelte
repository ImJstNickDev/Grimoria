<script lang="ts">
  import { onMount, tick, type Snippet } from 'svelte';
  import Icon from '../../ui/Icon.svelte';
  let {title, onclose, children, busy = false, wide = false, contained = false}: {
    title:string; onclose:()=>void; children:Snippet; busy?:boolean; wide?:boolean; contained?:boolean;
  } = $props();
  let dialog: HTMLDialogElement;
  const uid = $props.id();

  onMount(() => {
    const opener = document.activeElement;
    dialog.showModal();
    return () => void tick().then(() => {
      if (opener instanceof HTMLElement && opener.isConnected && !opener.closest('[inert], [hidden]')) opener.focus({preventScroll: true});
    });
  });

  $effect(() => {
    if (!contained) return;
    const viewport = window.visualViewport;
    if (!viewport) return;
    const fit = () => {
      dialog.style.setProperty('--companion-viewport', `${viewport.height}px`);
      dialog.style.setProperty('--companion-offset', `${viewport.offsetTop}px`);
    };
    fit();
    viewport.addEventListener('resize', fit);
    viewport.addEventListener('scroll', fit);
    return () => {
      viewport.removeEventListener('resize', fit);
      viewport.removeEventListener('scroll', fit);
    };
  });
</script>
<dialog bind:this={dialog} class:wide class:contained onclose={onclose} oncancel={(event) => { if (busy) event.preventDefault(); }}
  aria-busy={busy} data-pwa-update-blocked aria-labelledby={uid}>
  <header><h2 id={uid}>{title}</h2><button aria-label="Chiudi" type="button" class="dismiss" disabled={busy} onclick={()=>dialog.close()}><Icon name="x" /></button></header>
  {#if contained}<div class="dialog-body">{@render children()}</div>{:else}{@render children()}{/if}
</dialog>
<style>
  dialog{width:min(28rem, calc(100% - 2rem)); max-height:calc(100dvh - 2rem); overflow:auto; overscroll-behavior:contain; padding:var(--space-6); border:1px solid var(--border-strong); border-radius:var(--radius-panel); color:var(--ink); background:var(--surface); box-shadow:var(--shadow)}
  dialog.wide{width:min(38rem, calc(100% - 1.5rem))}
  dialog.contained[open]{display:grid;grid-template-rows:auto minmax(0,1fr);overflow:hidden;
    max-height:calc(var(--companion-viewport,100dvh) - 1.5rem);
    inset-block:var(--companion-offset,0px) max(0px, calc(100dvh - var(--companion-viewport,100dvh) - var(--companion-offset,0px)))}
  .dialog-body{display:grid;grid-template-rows:minmax(0,1fr);min-block-size:0;overflow:hidden}
  dialog::backdrop{background:var(--backdrop)}
  header{display:flex; gap:1rem; align-items:start; justify-content:space-between; margin-block-end:var(--space-4)}
  h2{margin:0; align-self:center; font:var(--review-title-size, 1.55rem)/1.16 var(--heading)}
  .dismiss{flex:none; display:grid;place-items:center; width:var(--control-min); height:var(--control-min); padding:0; background:transparent;border:0;color:var(--muted)}
  .dismiss:hover{background:var(--raised);color:var(--ink)}
  @media(max-width:34rem), (max-height:42rem){
    dialog.contained{padding:clamp(.65rem,3vw,1.05rem)}
    .contained header{margin-block-end:.6rem}
  }
</style>
