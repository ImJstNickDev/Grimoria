<script lang="ts">
  import { onDestroy, tick, untrack } from 'svelte';
  import { latestRequest } from '../campaigns/view';
  import HitPointForm from './HitPointForm.svelte';
  import { applyHitPoints, hitPointError, lostHitPointAccess, previewHitPoints, readHitPoints, staleHitPoints, uncertainHitPointResult } from './hp-api';
  import { prepareHitPointOperation, sameHitPointContext } from './hp-model';
  import type { HitPointView, PreparedOperation } from './hp-model';

  let {campaignId, characterId, revision, onUpdate}: {
    campaignId: string; characterId: string; revision: number; onUpdate?: (clear?: boolean) => void;
  } = $props();
  const uid = $props.id();
  const reads = latestRequest();
  const commits = latestRequest();
  let view = $state.raw<HitPointView | null>(null);
  let loaded = $state<{campaignId: string; characterId: string; revision: number} | null>(null);
  let correction = $state(0);
  let loading = $state(true);
  let saving = $state(false);
  let problem = $state('');
  let readProblem = $state('');
  let notice = $state('');
  let dialog = $state<HTMLDialogElement>();
  let opener = $state<HTMLButtonElement>();
  let open = $state(false);
  const currentScope = $derived(loaded?.campaignId === campaignId && loaded.characterId === characterId);
  const visible = $derived(currentScope ? view : null);
  const fresh = $derived(currentScope && loaded?.revision === revision && !loading && !!view);
  const canOpen = $derived(!!visible && allowsDialog(visible.capabilities));
  const correctionPending = $derived(!!visible?.capabilities.editCurrent && correction !== visible.hitPoints.current);

  onDestroy(() => {
    reads.cancel();
    commits.cancel();
  });

  function allowsDialog({applyDamage, applyHealing, grantTemporary, editMaximum, editTemporary, configureRules}: HitPointView['capabilities']) {
    return applyDamage || applyHealing || grantTemporary || editMaximum || editTemporary || configureRules;
  }

  async function refresh(nextCampaign = campaignId, nextCharacter = characterId, nextRevision = revision) {
    const request = reads.begin();
    loading = true;
    readProblem = '';
    try {
      const next = await readHitPoints(nextCampaign, nextCharacter, request.signal);
      if (!request.current() || nextCampaign !== campaignId || nextCharacter !== characterId || nextRevision !== revision) return;
      if (view && !sameHitPointContext(view, next)) {
        if (open && !saving) {
          dialog?.close();
          problem = 'La scheda è stata aggiornata. Riapri i comandi dei punti ferita.';
        }
        correction = next.hitPoints.current;
      } else if (!view) correction = next.hitPoints.current;
      view = next;
      loaded = {campaignId: nextCampaign, characterId: nextCharacter, revision: nextRevision};
      if (open && !allowsDialog(next.capabilities)) dialog?.close();
    } catch (error) {
      if (!request.current()) return;
      if (open) dialog?.close();
      view = null;
      loaded = null;
      readProblem = hitPointError(error, 'Impossibile caricare i punti ferita.');
    } finally {
      if (request.current()) loading = false;
    }
  }

  $effect(() => {
    const scope = [campaignId, characterId, revision] as const;
    untrack(() => void refresh(...scope));
  });

  async function showDialog() {
    if (!fresh || !canOpen || saving) return;
    notice = '';
    problem = '';
    open = true;
    await tick();
    if (open && dialog?.isConnected) dialog.showModal();
  }

  function closeDialog() {
    open = false;
    void tick().then(() => opener?.focus({preventScroll: true}));
  }

  function recheckAccess(error: unknown) {
    if (lostHitPointAccess(error)) {
      if (open) dialog?.close();
      view = null;
      loaded = null;
      notice = '';
      onUpdate?.(true);
    }
    void refresh();
  }

  async function preview(operation: PreparedOperation, signal: AbortSignal) {
    if (!fresh || !visible || !sameHitPointContext(operation, visible)) {
      throw new Error('stale preview');
    }
    try {
      return await previewHitPoints(campaignId, characterId, operation, signal);
    } catch (error) {
      if (!signal.aborted && staleHitPoints(error)) recheckAccess(error);
      throw error;
    }
  }

  async function submit(prepared: PreparedOperation) {
    if (!fresh || !visible || saving || !sameHitPointContext(prepared, visible)) return;
    const request = commits.begin();
    const target = {campaignId, characterId};
    saving = true;
    problem = '';
    notice = '';
    try {
      await applyHitPoints(target.campaignId, target.characterId, prepared, request.signal);
      if (!request.current() || target.campaignId !== campaignId || target.characterId !== characterId) return;
      if (open) dialog?.close();
      notice = prepared.operation.kind === 'setCurrent' ? 'PF correnti corretti' : 'Punti ferita aggiornati';
      void refresh();
      onUpdate?.();
    } catch (error) {
      if (!request.current()) return;
      problem = hitPointError(error, 'Esito non confermato. Controlla i punti ferita e la cronologia prima di ripetere l’operazione.');
      if (staleHitPoints(error) || uncertainHitPointResult(error)) {
        if (open) dialog?.close();
        recheckAccess(error);
      }
    } finally {
      if (request.current()) saving = false;
    }
  }

  function correctCurrent() {
    if (!visible?.capabilities.editCurrent || correction === visible.hitPoints.current) return;
    void submit(prepareHitPointOperation(visible, {kind: 'setCurrent', current: correction}));
  }
</script>

<section class="hit-points" aria-label="Punti ferita" aria-busy={loading || saving}
  data-pwa-update-blocked={saving || open || correctionPending ? '' : undefined}
  data-builder-writing={saving ? '' : undefined}>
  <div class="hit-points-value">
    <span class="hit-points-label">PF</span>
    {#if visible}
      {#if canOpen}
        <button type="button" class="shell-button hit-points-number" bind:this={opener} onclick={showDialog}
          aria-label="Operazioni punti ferita" aria-describedby={uid + '-value'} aria-haspopup="dialog" disabled={!fresh || saving}>
          <span id={uid + '-value'}>{visible.hitPoints.current} / {visible.hitPoints.maximum}</span>
        </button>
      {:else}
        <strong class="hit-points-number">{visible.hitPoints.current} / {visible.hitPoints.maximum}</strong>
      {/if}
      {#if visible.hitPoints.temporary > 0}
        <span class="hit-points-temporary">+{visible.hitPoints.temporary} temporanei</span>
      {/if}
    {:else}
      <span class="hit-points-number" aria-label="PF non disponibili">—</span>
    {/if}
  </div>
  {#if visible?.capabilities.editCurrent}
    <div class="hit-points-correction">
      <input id={uid + '-correction'} type="range" min="0" max={visible.hitPoints.maximum} step="1" bind:value={correction}
        aria-label="Correzione PF correnti" aria-valuetext={`${correction} PF`} disabled={!fresh || saving || visible.hitPoints.maximum === 0} />
      <output for={uid + '-correction'}>{correction}</output>
      <button type="button" class="shell-button shell-plain" onclick={correctCurrent}
        disabled={!fresh || saving || !correctionPending}>Correggi</button>
    </div>
  {/if}
  {#if readProblem}
    <p class="hit-points-message" role="alert">{readProblem}</p>
    <button class="shell-button shell-plain" type="button" onclick={() => refresh()}>Ricarica PF</button>
  {:else if problem && !open}
    <p class="hit-points-message" role="alert">{problem}</p>
  {/if}
  {#if notice}<p class="hit-points-message" role="status">{notice}</p>{/if}
</section>

{#if open && visible}
  <dialog class="hp-dialog" bind:this={dialog} aria-labelledby={uid + '-title'} onclose={closeDialog}
    oncancel={(event) => {if (saving) event.preventDefault();}}>
    <div class="hp-dialog-heading">
      <h2 id={uid + '-title'}>Punti ferita</h2>
      <button type="button" class="shell-button shell-plain" onclick={() => dialog?.close()} disabled={saving}>Chiudi</button>
    </div>
    <HitPointForm snapshot={visible} disabled={!fresh || saving} {problem} {preview} {submit} />
  </dialog>
{/if}

<style>
  .hit-points { min-inline-size: 0; }
  .hit-points-value { display: flex; align-items: baseline; flex-wrap: wrap; gap: var(--space-1) var(--space-2); }
  .hit-points-label, .hit-points-temporary { color: var(--muted); font-size: var(--caption-size); }
  .hit-points-temporary { font-variant-numeric: var(--numeric); }
  .hit-points-number { font-size: var(--stat-size); font-variant-numeric: var(--numeric); font-weight: var(--weight-semibold); }
  button.hit-points-number { padding-block: 0; }
  .hit-points-correction { display: flex; align-items: center; gap: var(--space-1); max-inline-size: 20rem; }
  .hit-points-correction input { min-inline-size: 0; inline-size: 6rem; flex: 1 1 6rem; min-block-size: var(--control-min); margin: 0; accent-color: var(--accent); }
  .hit-points-correction output { font-size: var(--caption-size); font-variant-numeric: var(--numeric); min-inline-size: 2ch; text-align: end; }
  .hit-points-message { margin: 0; color: var(--muted); font-size: var(--caption-size); }
  .hit-points-message[role='alert'] { color: var(--error); }
  .hp-dialog {
    --hp-top: max(var(--space-2), env(safe-area-inset-top, 0px));
    --hp-right: max(var(--space-2), env(safe-area-inset-right, 0px));
    --hp-bottom: max(var(--space-2), env(safe-area-inset-bottom, 0px));
    --hp-left: max(var(--space-2), env(safe-area-inset-left, 0px));
    box-sizing: border-box;
    inset: var(--hp-top) var(--hp-right) var(--hp-bottom) var(--hp-left);
    inline-size: min(38rem, calc(100% - var(--hp-left) - var(--hp-right)));
    max-block-size: calc(100dvh - var(--hp-top) - var(--hp-bottom));
    overflow: auto;
    scroll-padding-block: calc(var(--control-min) + var(--space-3)) calc(var(--control-min) + var(--space-4));
    margin: auto;
    padding: var(--density-padding);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-panel);
    background: var(--surface);
    color: var(--ink);
    box-shadow: var(--shadow);
  }
  .hp-dialog::backdrop { background: var(--backdrop); }
  .hp-dialog-heading {
    position: sticky;
    inset-block-start: 0;
    z-index: 1;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    padding-block-end: var(--space-2);
    background: var(--surface);
  }
  .hp-dialog-heading h2 { margin: 0; font: var(--subsection-size) / var(--subsection-line-height) var(--heading); }
</style>
