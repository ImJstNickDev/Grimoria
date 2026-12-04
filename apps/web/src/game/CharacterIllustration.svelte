<script lang="ts">
  import { tick, untrack, onDestroy } from 'svelte';
  import { api } from '../ui/api';
  import { campaignError, campaignPath, errorStatus } from '../campaigns/api';
  import { newCommandId } from './command';

  type Point = [number, number];
  type Original = {url: string | null; focalPoint: Point | null; membershipEpoch: string};
  let {campaignId, characterId, portrait, revision, shortcut, onUpdate}: {
    campaignId: string; characterId: string; portrait?: string | null; revision: number; shortcut: number; onUpdate: () => void;
  } = $props();
  const id = $props.id();
  const endpoint = $derived(`${campaignPath(campaignId)}/characters/${encodeURIComponent(characterId)}/illustration`);
  let trigger = $state<HTMLButtonElement>();
  let input = $state<HTMLInputElement>();
  let editor = $state<HTMLDivElement>();
  let originalImage = $state<HTMLImageElement>();
  let originalRatio = $state(1);
  let original = $state<Original | null>(null);
  let file = $state<File | null>(null);
  let objectUrl = $state('');
  let point = $state<Point | null>(null);
  let confirmingRemoval = $state(false);
  let loading = $state(false);
  let saving = $state(false);
  let invalidPreview = $state(false);
  let problem = $state('');
  let notice = $state('');
  let width = $state(0);
  let height = $state(0);
  let handled = 0;
  let disposed = false;
  let generation = 0;
  let retry = '';
  let previousRevision = -1;
  const src = $derived(objectUrl || original?.url);
  const dirty = $derived(!!file || confirmingRemoval || (original && String(point) !== String(original.focalPoint)));

  function reset() {
    generation++;
    if (objectUrl) URL.revokeObjectURL(objectUrl);
    file = null;
    original = null;
    objectUrl = '';
    invalidPreview = false;
    originalRatio = 1;
    point = null;
    confirmingRemoval = false;
    retry = '';
    loading = false;
  }
  onDestroy(() => { disposed = true; reset(); });

  async function begin() {
    if (saving || loading) return;
    if (original) { editor?.focus(); return; }
    const current = ++generation;
    loading = true; problem = ''; notice = '';
    try {
      const result = await api<Original>(endpoint);
      if (current !== generation) return;
      previousRevision = revision;
      original = result;
      point = result.focalPoint;
      await tick(); editor?.focus();
    } catch (e) {
      if (!disposed) problem = campaignError(e, 'Impossibile leggere l’illustrazione.');
    } finally { if (current === generation) loading = false; }
  }

  $effect(() => {
    if (shortcut && shortcut !== handled) { handled = shortcut; untrack(() => void begin()); }
  });

  // Preserve a draft across unrelated events. Invalidate its baseline when
  // another device changes the image, focus or enrollment.
  $effect(() => {
    const rev = revision, base = original;
    if (!base || saving || rev === previousRevision) return;
    const controller = new AbortController();
    previousRevision = rev;
    api<Original>(endpoint, {signal: controller.signal}).then(now => {
      if (controller.signal.aborted || saving || now.url === base.url && String(now.focalPoint) === String(base.focalPoint) && now.membershipEpoch === base.membershipEpoch) return;
      reset(); problem = 'L’illustrazione è cambiata. Riaprila per riprendere la modifica.';
    }).catch(e => {
      if (controller.signal.aborted) return;
      if ([401,403,404].includes(errorStatus(e) ?? 0)) reset();
      problem = campaignError(e,'Impossibile aggiornare l’illustrazione.');
    });
    return () => controller.abort();
  });

  function select(event: Event & {currentTarget: HTMLInputElement}) {
    const chosen = event.currentTarget.files?.[0];
    event.currentTarget.value = '';
    if (!chosen) return;
    if (!['image/png','image/jpeg','image/webp'].includes(chosen.type) || chosen.size < 1 || chosen.size > 5 * 1024 * 1024) {
      problem = 'Scegli un’immagine PNG, JPEG o WebP fino a 5 MiB.'; return;
    }
    if (objectUrl) URL.revokeObjectURL(objectUrl);
    file = chosen;
    invalidPreview = false;
    objectUrl = URL.createObjectURL(chosen);
    point = [50, 50];
    retry = '';
    problem = '';
    confirmingRemoval = false;
  }
  function place(event: PointerEvent & {currentTarget: HTMLButtonElement}) {
    if (event.type === 'pointerdown') {
      if (!event.isPrimary || event.button !== 0) return;
      event.currentTarget.setPointerCapture(event.pointerId);
    } else if (!event.currentTarget.hasPointerCapture(event.pointerId)) return;
    const box = originalImage?.getBoundingClientRect();
    if (!box?.width || !box.height) return;
    const percent = (n: number) => Math.min(100, Math.max(0, Math.round(n * 100)));
    point = [percent((event.clientX-box.left)/box.width),percent((event.clientY-box.top)/box.height)]; retry = '';
  }
  function move(event: KeyboardEvent) {
    const arrows: Record<string, Point> = {ArrowLeft:[-1,0],ArrowRight:[1,0],ArrowUp:[0,-1],ArrowDown:[0,1]};
    if (!arrows[event.key]) return;
    event.preventDefault();
    const base = point || legacyFocus();
    const [dx, dy] = arrows[event.key];
    point = [Math.min(100, Math.max(0, base[0] + dx)), Math.min(100, Math.max(0, base[1] + dy))];
    retry = '';
  }
  function legacyFocus(): Point {
    const css = getComputedStyle(editor!);
    return [parseFloat(css.getPropertyValue('--default-focus-x') || '94'), parseFloat(css.getPropertyValue('--default-focus-y') || '22')];
  }
  async function save(remove = false) {
    if (!original || saving) return;
    saving = true; problem = ''; notice = '';
    try {
      const commandId = retry ||= newCommandId();
      const body = {protocolVersion:1,commandId,expectedMembershipEpoch:original.membershipEpoch,
        expectedToken:original.url?.split('/').pop() ?? null};
      if (remove) await api(endpoint,{method:'DELETE',body});
      else if (file) {
        const content = await new Promise<string>((resolve,reject) => {
          const reader = new FileReader();
          reader.onload = () => resolve(String(reader.result).split(',')[1]);
          reader.onerror = () => reject(reader.error);
          reader.readAsDataURL(file!);
        });
        if (disposed) return;
        await api(endpoint,{method:'PUT',body:{...body,expectedFocalPoint:original.focalPoint,focalPoint:point,mediaType:file.type,content}});
      } else await api(endpoint,{method:'PATCH',body:{...body,expectedFocalPoint:original.focalPoint,focalPoint:point}});
      if (disposed) return;
      reset();
      notice = remove ? 'Illustrazione rimossa.' : 'Illustrazione aggiornata.';
      onUpdate();
      await tick(); trigger?.focus();
    } catch (e) {
      if (disposed) return;
      if ([401,403,404,409].includes(errorStatus(e) ?? 0)) { reset(); onUpdate(); }
      problem = campaignError(e,'Impossibile salvare l’illustrazione. Riprova.');
    } finally {saving = false;}
  }
</script>

<section class="portrait-section" data-pwa-update-blocked={dirty || saving ? '' : undefined}
  data-builder-dirty={dirty ? '' : undefined} data-builder-writing={saving ? '' : undefined}>
  <h3>Illustrazione</h3>
  {#if !original}
    <button class="source-link" type="button" disabled={loading} bind:this={trigger} onclick={begin}>{portrait ? 'Gestisci illustrazione' : 'Carica illustrazione'}</button>
  {:else}
    <div bind:this={editor} tabindex="-1" aria-label="Gestione illustrazione" role="group">
      <input hidden type="file" accept="image/png,image/jpeg,image/webp" aria-label="File illustrazione" bind:this={input} onchange={select}/>
      <div class="campaign-actions">
        <button type="button" disabled={saving} onclick={() => input?.click()}>{original.url ? 'Sostituisci illustrazione' : 'Scegli immagine'}</button>
        {#if original.url && !confirmingRemoval}<button type="button" disabled={saving} onclick={() => {confirmingRemoval = true; retry = '';}}>Rimuovi illustrazione</button>{/if}
      </div>
      <p class="campaign-muted">PNG, JPEG o WebP fino a 5 MiB. Una nuova illustrazione parte privata.</p>
      {#if confirmingRemoval}
        <p>Rimuovere l’illustrazione e revocarne le rivelazioni?</p>
        <button type="button" disabled={saving} onclick={() => save(true)}>Conferma rimozione</button>
      {:else if src}
        <p id={id + '-crop-help'} class="campaign-muted">Indica il punto focale sull’immagine intera. Puoi trascinarlo o spostarlo con i tasti freccia.</p>
        <div class="measurement" aria-hidden="true" bind:clientWidth={width} bind:clientHeight={height}></div>
        <div class="portrait-views">
          <figure>
            <figcaption>Immagine intera</figcaption>
            <button class="focus-map" type="button" aria-label="Posiziona il punto focale" aria-describedby={id + '-crop-help'} disabled={saving} style:--source-ratio={originalRatio}
              onpointerdown={place} onpointermove={place} onkeydown={move}
              onclick={e => { if (!e.detail && !point) point = legacyFocus(); }}>
              <span class="image-map">
                <img alt="" bind:this={originalImage} src={src} draggable="false"
                  onload={() => {if (originalImage) originalRatio = originalImage.naturalWidth / originalImage.naturalHeight;}}
                  onerror={() => {invalidPreview = true; problem = 'Impossibile visualizzare l’immagine. Scegli un altro file.';}} />
                <span class="marker" style:left={point ? `${point[0]}%` : undefined} style:top={point ? `${point[1]}%` : undefined}></span>
              </span>
            </button>
          </figure>
          <figure>
            <figcaption>Ritaglio nella scheda</figcaption>
            <div class="crop" style:aspect-ratio={width && height ? `${width} / ${height}` : '3 / 4'}
              style:--position={point ? `${point[0]}% ${point[1]}%` : undefined}>
              <img alt="Anteprima del ritaglio" src={src} draggable="false"/>
            </div>
          </figure>
        </div>
        {#if point}<span class="campaign-muted" aria-live="polite">{point[0]}% · {point[1]}%</span>{/if}
        <button class="campaign-primary" type="button" disabled={saving || !dirty || invalidPreview} onclick={() => save()}>Conferma illustrazione</button>
      {/if}
      <button type="button" disabled={saving} onclick={async () => {reset(); problem=''; await tick();trigger?.focus();}}>Annulla</button>
    </div>
  {/if}
  {#if problem}<p role="alert" class="campaign-problem">{problem}</p>{/if}
  {#if notice}<p role="status" class="campaign-feedback">{notice}</p>{/if}
</section>

<style>
  .portrait-section {position:relative; margin-block:var(--space-4);}
  .portrait-section [role=group] {display:grid; justify-items:start; gap:var(--space-2);}
  .portrait-section p {margin:0;}
  .measurement {position:absolute; left:0; top:0; inline-size:var(--art-width); block-size:var(--general-art-height); transform:scale(0); pointer-events:none;}
  .portrait-views {display:grid; grid-template-columns:repeat(auto-fit,minmax(min(100%,11rem),1fr)); gap:var(--space-3); width:min(100%,32rem);}
  .portrait-views figure {min-width:0; margin:0;}
  .portrait-views figcaption {margin-bottom:var(--space-1); color:var(--muted);}
  .focus-map {display:grid; place-items:center; width:min(100%,calc(16rem * var(--source-ratio))); max-width:100%; min-width:44px; min-height:44px;
    padding:0; border:0; background:transparent; touch-action:none; cursor:crosshair;}
  .image-map {display:block; position:relative; width:100%; max-width:calc(16rem * var(--source-ratio));}
  .image-map img {display:block; width:100%; height:auto;}
  .crop {position:relative; width:100%; background:var(--bg); border-radius:var(--radius-control); overflow:hidden;}
  .crop img {display:block; position:absolute; inset:0; width:100%; height:100%; object-fit:cover; object-position:var(--position,var(--default-focus-x,94%) var(--default-focus-y,22%));
    mask-image:var(--portrait-mask);}
  .crop::after {content:"";position:absolute;inset:0;pointer-events:none;
    background:var(--portrait-wash);}
  .marker {position:absolute; z-index:1; left:var(--default-focus-x,94%); top:var(--default-focus-y,22%); width:1rem; height:1rem; transform:translate(-50%,-50%); border:2px solid white; box-shadow:0 0 0 1px black; border-radius:50%; pointer-events:none;}
</style>
