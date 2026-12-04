<script lang="ts">
  import { onDestroy, tick, untrack } from 'svelte';
  import { latestRequest } from '../../campaigns/view';
  import { builderError } from '../../builder/api';
  import { newCommandId } from '../command';
  import { changeEffects, readEffects, type EffectOperation, type EffectView, type RuntimeEffect } from '../effects-api';
  import { lostHitPointAccess, uncertainHitPointResult } from '../hp-api';
  import { ApiError } from '../../ui/api';
  import EffectEditor from './EffectEditor.svelte';
  import EffectHud from './EffectHud.svelte';
  import EffectSource from './EffectSource.svelte';
  import { companionEffect } from './effect-model';

  let {campaignId, characterId, revision, open, onclose, onUpdate, count = $bindable(0)}: {
    campaignId: string; characterId: string; revision: number; open: boolean; count?: number;
    onclose: () => void; onUpdate: (clear?: boolean) => void;
  } = $props();
  const reads = latestRequest();
  const writes = latestRequest();
  let view = $state.raw<EffectView | null>(null);
  let loading = $state(true);
  let busy = $state(false);
  let problem = $state('');
  let loadProblem = $state('');
  type EditAction = {
    kind: 'apply' | 'correct' | 'end'; context: EffectView; effect?: RuntimeEffect;
    retry?: {key: string; id: string};
  };
  let action = $state.raw<EditAction | null>(null);
  let opener: HTMLElement | null = null;
  let confirmEnd = $state<HTMLButtonElement>();
  const effects = $derived((view?.effects ?? []).map(companionEffect));
  const sources = $derived(new Map(view?.effects.map(effect => [effect.id, effect.reference])));
  $effect(() => { count = effects.length; });

  async function refresh(preserveUncertainAttempt = false) {
    const req = reads.begin();
    loading = true;
    loadProblem = '';
    try {
      const current = await readEffects(campaignId, characterId, req.signal);
      if (req.current()) {
        view = current;
        if (!current.canManage) action = null;
      }
    } catch (error) {
      if (!req.current()) return;
      if (!preserveUncertainAttempt || lostHitPointAccess(error)) {
        view = null;
        action = null;
      }
      loadProblem = builderError(error, 'Gli effetti della scheda non sono disponibili.');
    } finally {
      if (req.current()) loading = false;
    }
  }

  $effect(() => {
    void campaignId; void characterId; void revision;
    untrack(() => void refresh());
    return () => reads.cancel();
  });
  $effect(() => {
    if (!open) { action = null; problem = ''; opener = null; }
  });
  onDestroy(() => writes.cancel());

  async function begin(kind: 'apply' | 'correct' | 'end', id?: string) {
    if (!view?.canManage || loading || busy) return;
    opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    problem = '';
    action = {kind, context: view, effect: view.effects.find(effect => effect.id === id)};
    if (kind === 'end') { await tick(); confirmEnd?.focus(); }
  }

  async function finish() {
    const id = action?.effect?.id;
    action = null;
    await tick();
    if (!open) return;
    if (opener?.isConnected) opener.focus({preventScroll: true});
    else {
      const root = document.querySelector('.effects-drawer[open]');
      const target = id && root?.querySelector<HTMLElement>(`[data-effect-id="${CSS.escape(id)}"] summary`);
      (target || root?.querySelector<HTMLElement>('[data-add-effect], .exit'))?.focus({preventScroll: true});
    }
  }

  async function commit(operation: EffectOperation) {
    if (!view?.canManage || !action || busy || loading) return;
    const key = JSON.stringify(operation);
    const edit = action;
    const attempt = edit.retry?.key === key ? edit.retry : {key, id: newCommandId()};
    const req = writes.begin();
    problem = '';
    busy = true;
    try {
      await changeEffects(campaignId, characterId, edit.context, operation, attempt.id, req.signal);
      if (!req.current()) return;
      onUpdate();
      await refresh();
      await finish();
    } catch (error) {
      if (!req.current()) return;
      if (uncertainHitPointResult(error)) {
        edit.retry = attempt;
        await refresh(true);
      } else delete edit.retry;
      if (lostHitPointAccess(error)) {
        view = null; action = null; onclose(); onUpdate(true);
      } else {
        const conflict = error instanceof ApiError && error.status === 409;
        if (conflict) { await refresh(); await finish(); }
        problem = conflict ? 'La scheda è cambiata. Controlla gli effetti aggiornati e ripeti l’operazione.'
          : edit.retry ? 'Esito non confermato. Riprova per verificare la stessa operazione.'
          : builderError(error, 'Effetto non aggiornato. Riprova.');
      }
    } finally {
      if (req.current()) busy = false;
    }
  }
</script>

{#if busy}<span hidden data-builder-writing data-pwa-update-blocked></span>{/if}
<EffectHud {open} {effects} {onclose} ready={view !== null} editing={!!action && !!view?.canManage}>
  {#snippet actions(id: string)}
    {@const reference = sources.get(id)}
    {#if reference}<EffectSource {campaignId} {reference} {revision} />{/if}
    {#if view?.canManage}
      <div class="effect-actions">
        <button type="button" class="shell-button" disabled={busy || loading} onclick={() => begin('correct', id)}>Correggi effetto</button>
        <button type="button" class="shell-button" disabled={busy || loading} onclick={() => begin('end', id)}>Termina effetto</button>
      </div>
    {/if}
  {/snippet}
  {#snippet management()}
    {#if loadProblem}
      <p class="campaign-problem" role="alert">{loadProblem}</p>
      <button type="button" class="shell-button" onclick={() => refresh(!!action?.retry)}>Ricarica effetti</button>
    {:else if loading && !view}<p role="status">Caricamento effetti…</p>{/if}
    {#if problem}<p class="campaign-problem" role="alert">{problem}</p>{/if}
    {#if view?.canManage}
      {#if action?.kind === 'end' && action.effect}
        {@const effectId = action.effect.id}
        <h3>Terminare {action.effect.name}?</h3>
        <div class="effect-actions">
          <button type="button" class="shell-button" bind:this={confirmEnd} disabled={busy || loading} onclick={() => commit({kind: 'end', effectId})}>Conferma termine</button>
          <button type="button" class="shell-button" disabled={busy} onclick={finish}>Annulla</button>
        </div>
      {:else if action}
        <EffectEditor {campaignId} initial={action.effect} busy={busy || loading} oncancel={finish}
          onapply={(effect) => commit(action?.effect ? {kind: 'correct', effectId: action.effect.id, effect} : {kind: 'apply', effect})} />
      {:else}
        <div class="effect-actions"><button type="button" class="shell-button" data-add-effect disabled={busy || loading} onclick={() => begin('apply')}>Applica effetto</button></div>
      {/if}
    {/if}
  {/snippet}
</EffectHud>

<style>
  .effect-actions { display: flex; flex-wrap: wrap; align-items: center; gap: var(--space-2); margin-block: var(--space-3); }
</style>
