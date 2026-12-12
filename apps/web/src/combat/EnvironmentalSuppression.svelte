<script lang="ts">
  import { campaignPath } from '../campaigns/api';
  import type { EntryRef } from '../builder/api';
  import { newCommandId } from '../game/command';
  import CompanionDialog from '../game/runtime/CompanionDialog.svelte';
  import { api } from '../ui/api';
  import { combatError, uncertainCombatResult } from './api';

  let { campaignId, revision, onchanged }: { campaignId: string; revision: number; onchanged: () => void } = $props();
  type Source = { source: EntryRef; name: string; requiresTotal: boolean };
  type Zone = { id: string; name: string; durationMinutes: number | null };
  type View = { sessionId: string | null; membershipEpoch: string; sources: Source[]; active: Zone[] };
  type Operation = {kind: 'attest'; source: EntryRef; name: string; physicalTotal?: number}
    | {kind: 'end'; zoneId: string; elapsedMinutes?: number};
  type Pending = { protocolVersion: 1; commandId: string; expectedSessionId: string;
    expectedMembershipEpoch: string; operation: Operation };

  let view = $state.raw<View>();
  let open = $state(false);
  let activeZone = $state<Zone>();
  let selected = $state('');
  let name = $state('');
  let total = $state<number>();
  let elapsed = $state<number>();
  let busy = $state(false);
  let error = $state('');
  let retry = $state.raw<Pending>();
  const path = $derived(`${campaignPath(campaignId)}/magic-suppression/zones`);
  const source = $derived(view?.sources.find(row => row.source.entryId === selected));

  $effect(() => {
    const url = path;
    void revision;
    const request = new AbortController();
    void api<View>(url, {signal: request.signal}).then(result => {
      if (!request.signal.aborted) view = result;
    }).catch(reason => {
      if (!request.signal.aborted) error = combatError(reason, 'Zone ambientali non disponibili.');
    });
    return () => request.abort();
  });

  function start(zone?: Zone) {
    activeZone = zone;
    elapsed = undefined;
    selected = view?.sources[0]?.source.entryId ?? '';
    name = '';
    total = undefined;
    error = '';
    open = true;
  }

  async function submit(operation?: Operation) {
    if (busy) return;
    const pending: Pending | undefined = retry ?? (operation && view?.sessionId ? {
      protocolVersion: 1, commandId: newCommandId(), expectedSessionId: view.sessionId,
      expectedMembershipEpoch: view.membershipEpoch, operation,
    } : undefined);
    if (!pending) return;
    busy = true;
    error = '';
    try {
      await api(path, {method: 'POST', body: pending});
      retry = undefined;
      open = false;
      onchanged();
      void api<View>(path).then(result => { view = result; }).catch(() => {});
    } catch (reason) {
      retry = uncertainCombatResult(reason) ? pending : undefined;
      error = retry ? 'L’esito va verificato. Puoi inviare di nuovo lo stesso comando.' : combatError(reason, 'Operazione non riuscita.');
    } finally {
      busy = false;
    }
  }
</script>

{#if view && (view.sources.length || view.active.length)}
  <details class="cb-historical">
    <summary>Zone ambientali di antimagia</summary>
    {#if view.sources.length}
      <button class="shell-button" type="button" disabled={!view.sessionId} onclick={() => start()}>Attesta una zona</button>
    {/if}
    {#if view.active.length}
      <ul class="cb-list">
        {#each view.active as zone (zone.id)}
          <li><span>{zone.name}{zone.durationMinutes ? ` · ${zone.durationMinutes} min di gioco` : ''}</span>
            <button class="shell-button shell-plain" type="button" disabled={!view.sessionId} onclick={() => start(zone)}>Disattiva</button></li>
        {/each}
      </ul>
    {/if}
  </details>
{/if}

{#if open}
  <CompanionDialog title={activeZone ? `Disattiva ${activeZone.name}` : 'Attesta una zona di antimagia'} onclose={() => { if (!busy && !retry) open = false; }}>
    <div class="cb-form">
      {#if error}<p class="shell-alert" role="alert">{error}</p>{/if}
      {#if retry}
        <button class="shell-button shell-primary" type="button" disabled={busy} onclick={() => void submit()}>Riprova il comando</button>
      {:else if activeZone}
        {#if activeZone.durationMinutes !== null}
          <label class="shell-field">Minuti di gioco trascorsi<input type="number" step="1" min={activeZone.durationMinutes} bind:value={elapsed} disabled={busy} /></label>
        {/if}
        <button class="shell-button shell-primary" type="button"
          disabled={busy || activeZone.durationMinutes !== null && (!Number.isInteger(elapsed) || elapsed! < activeZone.durationMinutes)}
          onclick={() => void submit({kind: 'end', zoneId: activeZone!.id, elapsedMinutes: elapsed})}>Conferma</button>
      {:else}
        <label class="shell-field">Fonte<select bind:value={selected} disabled={busy}>
          {#each view?.sources ?? [] as row (row.source.entryId)}<option value={row.source.entryId}>{row.name}</option>{/each}
        </select></label>
        <label class="shell-field">Nome della zona<input type="text" bind:value={name} maxlength="100" disabled={busy} /></label>
        {#if source?.requiresTotal}<label class="shell-field">Totale del tiro fisico<input type="number" step="1" bind:value={total} disabled={busy} /></label>{/if}
        <button class="shell-button shell-primary" type="button"
          disabled={!source || !name.trim() || busy || source.requiresTotal && !Number.isInteger(total)}
          onclick={() => { if (source) void submit({kind: 'attest', source: source.source, name, physicalTotal: source.requiresTotal ? total : undefined}); }}>Attesta</button>
      {/if}
    </div>
  </CompanionDialog>
{/if}
