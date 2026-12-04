<script lang="ts">
  import { onMount, tick, type Snippet } from 'svelte';
  import Icon from '../../ui/Icon.svelte';
  let {title, onclose, children, busy = false, wide = false}: {title:string; onclose:()=>void; children:Snippet; busy?:boolean; wide?:boolean} = $props();
  let dialog: HTMLDialogElement;
  const uid = $props.id();

  onMount(() => {
    const opener = document.activeElement;
    dialog.showModal();
    return () => void tick().then(() => {
      if (opener instanceof HTMLElement && opener.isConnected && !opener.closest('[inert], [hidden]')) opener.focus({preventScroll: true});
    });
  });
</script>
<dialog bind:this={dialog} class:wide onclose={onclose} oncancel={(event) => { if (busy) event.preventDefault(); }}
  aria-busy={busy} data-pwa-update-blocked aria-labelledby={uid}>
  <header><h2 id={uid}>{title}</h2><button aria-label="Chiudi" type="button" class="dismiss" disabled={busy} onclick={()=>dialog.close()}><Icon name="x" /></button></header>
  {@render children()}
</dialog>
<style>
  dialog{width:min(28rem, calc(100% - 2rem)); max-height:calc(100dvh - 2rem); overflow:auto; overscroll-behavior:contain; padding:var(--space-6); border:1px solid var(--border-strong); border-radius:var(--radius-panel); color:var(--ink); background:var(--surface); box-shadow:var(--shadow)}
  dialog.wide{width:min(38rem, calc(100% - 1.5rem))}
  dialog::backdrop{background:var(--backdrop)}
  header{display:flex; gap:1rem; align-items:start; justify-content:space-between; margin-block-end:var(--space-4)}
  h2{margin:0; align-self:center; font:var(--review-title-size, 1.55rem)/1.16 var(--heading)}
  .dismiss{flex:none; display:grid;place-items:center; width:var(--control-min); height:var(--control-min); padding:0; background:transparent;border:0;color:var(--muted)}
  .dismiss:hover{background:var(--raised);color:var(--ink)}
</style>
