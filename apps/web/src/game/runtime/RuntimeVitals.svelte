<script lang="ts">
  import { onDestroy, untrack } from 'svelte';
  import { latestRequest } from '../../campaigns/view';
  import Icon from '../../ui/Icon.svelte';
  import { applyHitPoints, hitPointError, lostHitPointAccess, previewHitPoints, readHitPoints, staleHitPoints, uncertainHitPointResult } from '../hp-api';
  import { sameHitPointContext } from '../hp-model';
  import type { HitPointView, PreparedOperation, VitalsState } from '../hp-model';
  import { newCommandId } from '../command';
  import type { RuntimeOperation, RuntimeView } from '../runtime-api';
  import HitPointForm from '../HitPointForm.svelte';
  import CompanionHealthDialog from './CompanionHealthDialog.svelte';
  import CompanionDeathDialog from './CompanionDeathDialog.svelte';
  import CompanionDialog from './CompanionDialog.svelte';
  import DamageReactionPrompt from './DamageReactionPrompt.svelte';

  let {
    campaignId, characterId, revision, healthOpen, deathOpen, preferDeathCorrection, inspirationOpen, inspiration, inspirationCapabilities,
    inspirationSource, canGrantResourceful = false, onClose, onVitals, onUpdate, onInspiration,
  }: {
    campaignId: string;
    characterId: string;
    revision: number;
    healthOpen: boolean;
    deathOpen: boolean;
    preferDeathCorrection?: boolean;
    inspirationOpen: boolean;
    inspiration?: RuntimeView['inspiration'];
    inspirationCapabilities?: RuntimeView['capabilities'];
    inspirationSource?: string;
    canGrantResourceful?: boolean;
    onClose: () => void;
    onVitals: (state: VitalsState) => void;
    onUpdate?: (clear?: boolean) => void;
    onInspiration?: (operation: RuntimeOperation) => Promise<void | boolean>;
  } = $props();

  const reads = latestRequest();
  const writes = latestRequest();
  let view = $state.raw<HitPointView | null>(null);
  let loaded = $state.raw<{ campaignId: string; characterId: string; revision: number }>();
  let loading = $state(true);
  let saving = $state(false);
  let problem = $state('');
  let readProblem = $state('');
  let status = $state('');
  let writeProblem = $state('');
  let admin = $state(false);
  let recipientId = $state('');
  let inspirationBusy = $state(false);
  const scope = $derived(loaded?.campaignId === campaignId && loaded.characterId === characterId);
  const visible = $derived(scope ? view : null);
  const ready = $derived(!!visible && loaded?.revision === revision && !loading && !saving);
  const cap = $derived(visible?.capabilities);
  const canManage = $derived(!!(cap?.applyDamage || cap?.applyHealing || cap?.grantTemporary));
  const canAdmin = $derived(!!(cap?.editCurrent || cap?.editMaximum || cap?.editTemporary || cap?.configureRules));
  const originLabels = { dungeonMaster: 'Il Dungeon Master', resourceful: 'Intraprendente', assignment: 'Assegnata da un altro personaggio' };
  const origin = $derived(inspirationSource || (inspiration?.origin && originLabels[inspiration.origin]));
  const canDeath = $derived(!!(cap?.recordDeathSave || cap?.correctDeathSaves));

  onDestroy(() => {
    reads.cancel();
    writes.cancel();
  });

  async function refresh(nextCampaign: string, nextCharacter: string, nextRevision: number) {
    const request = reads.begin();
    loading = true;
    readProblem = '';
    try {
      const updated = await readHitPoints(nextCampaign, nextCharacter, request.signal);
      if (!request.current() || nextCampaign !== campaignId || nextCharacter !== characterId || nextRevision !== revision) return;
      if (view && !sameHitPointContext(view, updated) && (healthOpen || deathOpen) && !saving) {
        close();
        writeProblem = 'La scheda è stata aggiornata. Riapri i comandi dei punti ferita.';
      }
      view = updated;
      loaded = { campaignId: nextCampaign, characterId: nextCharacter, revision: nextRevision };
    } catch (error) {
      if (!request.current()) return;
      if (healthOpen || deathOpen) close();
      view = null;
      loaded = undefined;
      readProblem = hitPointError(error, 'Impossibile caricare i punti ferita.');
      if (lostHitPointAccess(error)) onUpdate?.(true);
    } finally {
      if (request.current()) loading = false;
    }
  }

  $effect(() => {
    const args = [campaignId, characterId, revision] as const;
    untrack(() => void refresh(...args));
  });

  $effect(() => {
    const state = { view: visible, ready, problem: readProblem || writeProblem };
    untrack(() => onVitals(state));
  });

  $effect(() => {
    if (healthOpen || deathOpen || inspirationOpen) writeProblem = '';
  });

  function close() {
    admin = false;
    problem = '';
    recipientId = '';
    onClose();
  }

  function recheckAccess(error: unknown) {
    if (lostHitPointAccess(error)) {
      view = null;
      loaded = undefined;
      onUpdate?.(true);
    }
    void refresh(campaignId, characterId, revision);
  }

  async function preview(operation: PreparedOperation, signal: AbortSignal) {
    if (!ready || !visible || !sameHitPointContext(operation, visible)) throw new Error('stale preview');
    try {
      return await previewHitPoints(campaignId, characterId, operation, signal);
    } catch (error) {
      if (!signal.aborted && staleHitPoints(error)) recheckAccess(error);
      throw error;
    }
  }

  async function submit(prepared: PreparedOperation) {
    if (!ready || !visible || !sameHitPointContext(prepared, visible) || saving) return;
    const target = { campaignId, characterId };
    const request = writes.begin();
    const commandId = newCommandId();
    saving = true;
    problem = '';
    status = '';
    const send = () => applyHitPoints(target.campaignId, target.characterId, prepared, request.signal, commandId);
    try {
      let receipt;
      try {
        receipt = await send();
      } catch (error) {
        if (!request.current() || !uncertainHitPointResult(error)) throw error;
        receipt = await send();
      }
      if (!request.current() || target.campaignId !== campaignId || target.characterId !== characterId) return;
      // The receipt is already committed. A replay must not overwrite a newer projection.
      if (visible && sameHitPointContext(prepared, visible) && receipt.commandId === commandId && receipt.revision > visible.revision) {
        reads.cancel();
        loading = true;
        view = {
          ...visible, revision: receipt.revision,
          hitPoints: receipt.resolution?.after ?? visible.hitPoints,
          life: receipt.life ?? visible.life,
        };
      }
      close();
      status = prepared.operation.kind === 'deathSave' ? 'Tiro registrato.' : 'Punti ferita aggiornati.';
      // The campaign refresh also revalidates capabilities and the session epoch.
      if (onUpdate) onUpdate();
      else void refresh(campaignId, characterId, revision);
    } catch (error) {
      if (!request.current() || target.campaignId !== campaignId || target.characterId !== characterId) return;
      const message = hitPointError(error, 'Esito non confermato. Controlla la scheda e la cronologia prima di ripetere l’operazione.');
      if (staleHitPoints(error) || uncertainHitPointResult(error)) {
        close();
        writeProblem = message;
        recheckAccess(error);
      } else {
        problem = message;
      }
    } finally {
      if (request.current()) saving = false;
    }
  }

  async function changeInspiration(operation: RuntimeOperation) {
    if (inspirationBusy || !onInspiration) return;
    inspirationBusy = true;
    problem = '';
    try {
      const applied = await onInspiration(operation);
      if (applied !== false) close();
      else problem = 'Operazione non confermata. Controlla lo stato aggiornato.';
    } catch (error) {
      problem = hitPointError(error, 'Impossibile aggiornare l’Ispirazione eroica.');
    } finally {
      inspirationBusy = false;
    }
  }
</script>

<span class="status" role="status">{status}</span>
{#if (saving || inspirationBusy)}
  <span hidden data-builder-writing data-pwa-update-blocked></span>
{/if}

{#if visible?.sessionId}
  <DamageReactionPrompt target={{campaignId, characterId}} revision={visible.revision}
    membershipEpoch={visible.membershipEpoch} canCancel={visible.capabilities.overrideDamage}
    onchange={() => onUpdate ? onUpdate() : void refresh(campaignId, characterId, revision)} />
{/if}
{#if healthOpen && visible}
  {#if canAdmin && (admin || !canManage)}
    <CompanionDialog title="Correzioni dei punti ferita" onclose={close} busy={saving}>
      <HitPointForm snapshot={visible} disabled={!ready} {problem} {preview} {submit} administrativeOnly />
    </CompanionDialog>
  {:else if canManage}
    <CompanionHealthDialog snapshot={visible} busy={saving} checking={!ready} {problem} onclose={close} {preview} {submit} reactionTarget={{campaignId, characterId}}
      onReactionChanged={() => onUpdate ? onUpdate() : void refresh(campaignId, characterId, revision)}
      onadmin={canAdmin ? () => { admin = true; problem = ''; } : undefined} />
  {/if}
{:else if deathOpen && visible && canDeath}
  <CompanionDeathDialog snapshot={visible} preferCorrection={preferDeathCorrection} busy={saving} checking={!ready} {problem} onclose={close} {preview} {submit} />
{:else if inspirationOpen}
  <CompanionDialog title="Ispirazione eroica" onclose={close} busy={inspirationBusy}>
    {#if inspiration}
      <p class="inspiration-state"><Icon name="inspiration" size={28} /> {inspiration.available ? 'Disponibile' : 'Assente'}</p>
      {#if origin}<p class="source">{origin}</p>{/if}
      {#if inspiration.available && inspirationCapabilities?.spendInspiration}
        <p>Ritira subito un dado del tiro fisico e usa il nuovo risultato.</p>
      {/if}
      {#if inspiration.excess && inspirationCapabilities?.assignInspiration}
        <form class="recipient" onsubmit={event => {
          event.preventDefault();
          if (recipientId) void changeInspiration({ kind: 'assignInspiration', recipientId });
        }}>
          {#if inspiration.recipients.length}
            <label>Destina la nuova Ispirazione
              <select bind:value={recipientId} disabled={inspirationBusy}>
                <option value="">Scegli un personaggio</option>
                {#each inspiration.recipients as recipient (recipient.id)}<option value={recipient.id}>{recipient.name}</option>{/each}
              </select>
            </label>
            <button type="submit" class="shell-button shell-primary" disabled={inspirationBusy || !recipientId}>Assegna</button>
          {:else}
            <p>Nessun personaggio idoneo disponibile.</p>
          {/if}
        </form>
      {/if}
      {#if problem}<p class="problem" role="alert">{problem}</p>{/if}
      <div class="inspiration-actions">
        {#if inspirationCapabilities?.grantInspiration && !inspiration.excess}
          <button type="button" class="shell-button" disabled={inspirationBusy} onclick={() => changeInspiration({ kind: 'grantInspiration' })}>Concedi</button>
        {/if}
        {#if canGrantResourceful && !inspiration.excess}
          <button type="button" class="shell-button shell-plain" disabled={inspirationBusy}
            onclick={() => changeInspiration({ kind: 'grantInspiration', fromResourceful: true })}>Registra Ispirazione dal riposo lungo</button>
        {/if}
        {#if inspiration.excess && inspirationCapabilities?.assignInspiration}
          <button type="button" class="shell-button shell-plain" disabled={inspirationBusy}
            onclick={() => changeInspiration({ kind: 'discardInspirationExcess' })}>Rinuncia alla nuova Ispirazione</button>
        {/if}
        {#if inspiration.available && inspirationCapabilities?.spendInspiration}
          <button type="button" class="shell-button shell-primary" disabled={inspirationBusy} onclick={() => changeInspiration({ kind: 'spendInspiration' })}>Spendi Ispirazione</button>
        {/if}
      </div>
    {:else}
      <p>Ispirazione eroica non disponibile.</p>
    {/if}
  </CompanionDialog>
{/if}

<style>
  .status { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
  .inspiration-state { display: flex; align-items: center; gap: var(--space-2); color: var(--accent); font-weight: var(--weight-semibold); }
  .source { color: var(--muted); }
  .problem { color: var(--error); }
  .inspiration-actions { display: flex; flex-wrap: wrap; gap: var(--space-2); justify-content: flex-end; }
  .recipient, .recipient label { display: grid; gap: var(--space-2); }
  .recipient { margin-block: var(--space-4); }
  .recipient button { justify-self: end; }
</style>
