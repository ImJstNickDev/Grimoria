<script lang="ts">
  import CompanionDialog from '../game/runtime/CompanionDialog.svelte';
  import NumberKeypad from '../game/runtime/NumberKeypad.svelte';
  import CombatCommandStatus from './CombatCommandStatus.svelte';
  import type { CreatureActionView } from './model';
  import type { CombatSession } from './session.svelte';

  let { participantId, actions, session }: {
    participantId: string; actions: CreatureActionView; session: CombatSession;
  } = $props();
  type Dialog =
    | { kind: 'rollRecharge'; id: string; name: string; minimum: number; visit: number }
    | { kind: 'correctRecharge'; id: string; name: string }
    | { kind: 'correctLegendary'; name: string }
    | { kind: 'setLair'; name: string };
  let dialog = $state<Dialog>();
  let revision = $state<number>();
  let face = $state<number>();
  let remaining = $state<number>();
  let ready = $state(false);
  let inLair = $state(false);
  let reason = $state('');
  let unlockAction = $state('');
  let reopenWindow = $state(false);
  const spentWindow = $derived(actions.legendary?.spentWindowId);
  const usedOptions = $derived(actions.legendary?.actions.filter(row => row.usedThisCycle) ?? []);
  const writing = $derived(session.busy || session.uncertain);

  function open(next: Dialog) {
    revision = session.view?.active?.revision;
    dialog = next;
    face = undefined;
    remaining = actions.legendary?.remaining;
    reason = '';
    unlockAction = '';
    reopenWindow = false;
  }
  function close() { dialog = undefined; }
  function apply(operation: string, detail: object, expectedRevision?: number) {
    return session.command('creatureAction', { participantId, operation, ...detail }, expectedRevision);
  }
  async function submit(event: SubmitEvent) {
    event.preventDefault();
    const current = dialog;
    if (!current) return;
    const payload = current.kind === 'rollRecharge' ? { actionId: current.id, visit: current.visit, face }
      : current.kind === 'correctRecharge' ? { actionId: current.id, ready, reason: reason.trim() }
      : current.kind === 'correctLegendary' ? { remaining, reason: reason.trim(), unlockActionId: unlockAction || undefined,
        reopenWindowId: reopenWindow ? spentWindow : undefined }
      : { inLair, reason: reason.trim() };
    if (await apply(current.kind, payload, revision)) close();
  }
</script>

{#if actions.recharge.length}
  <section class="cb-stat-section" aria-label="Ricariche della creatura">
    <h4>Ricariche della creatura</h4>
    <ul class="cb-list">
      {#each actions.recharge as action (action.id)}
        <li>
          <strong>{action.name}</strong>
          <p class="shell-hint">{action.ready ? 'Disponibile' : 'Da ricaricare'} · d6 {action.minimum}{action.minimum < 6 ? '–6' : ''}{action.lastRoll !== null ? ` · Ultimo risultato ${action.lastRoll}` : ''}</p>
          <div class="cb-actions">
            {#if action.canUse}
              <button type="button" class="shell-button" disabled={writing}
                onclick={() => apply('useRecharge', { actionId: action.id, visit: actions.visit })}>Registra uso</button>
            {/if}
            {#if action.canRoll && actions.visit !== null}
              <button type="button" class="shell-button" disabled={writing}
                onclick={() => open({ kind: 'rollRecharge', id: action.id, name: action.name, minimum: action.minimum, visit: actions.visit! })}>Registra d6</button>
            {/if}
            <button type="button" class="shell-button shell-plain" disabled={writing}
              aria-label={'Correggi la ricarica di ' + action.name}
              onclick={() => { ready = action.ready; open({ kind: 'correctRecharge', id: action.id, name: 'Correggi ricarica' }); }}>Correggi</button>
          </div>
        </li>
      {/each}
    </ul>
  </section>
{/if}

{#if actions.legendary}
  {@const legendary = actions.legendary}
  <section class="cb-stat-section" aria-label="Usi leggendari">
    <h4>Usi leggendari</h4>
    <p class="shell-hint">{legendary.remaining} / {legendary.maximum} usi disponibili{legendary.inLair ? ' · Nella tana' : ''}</p>
    <ul class="cb-list">
      {#each legendary.actions as action (action.id)}
        <li>
          <strong>{action.name}</strong> · {action.cost} {action.cost === 1 ? 'uso' : 'usi'}
          {#if action.canUse}
            <button type="button" class="shell-button" disabled={writing} aria-label={'Registra ' + action.name}
              onclick={() => apply('useLegendary', { actionId: action.id, windowId: legendary.windowId })}>Registra</button>
          {/if}
        </li>
      {/each}
    </ul>
    <div class="cb-actions">
      <button type="button" class="shell-button shell-plain" disabled={writing}
        onclick={() => open({ kind: 'correctLegendary', name: 'Correggi usi leggendari' })}>Correggi saldo</button>
      {#if legendary.hasLair}
        <button type="button" class="shell-button shell-plain" disabled={writing}
          onclick={() => { inLair = legendary.inLair; open({ kind: 'setLair', name: 'Contesto della tana' }); }}>Contesto della tana</button>
      {/if}
    </div>
  </section>
{/if}

{#if dialog}
  <CompanionDialog title={dialog.name} busy={session.busy} onclose={close}>
    <CombatCommandStatus {session} onresolved={close} />
    {#if revision !== session.view?.active?.revision && !writing}
      <p class="shell-hint">L’incontro è cambiato. Chiudi e riapri il comando dallo stato aggiornato.</p>
    {/if}
    <form class="cb-form" onsubmit={submit}>
      {#if dialog.kind === 'rollRecharge'}
        <NumberKeypad label="Risultato fisico del d6" min={1} max={6} value={face} onchange={value => face = value} />
      {:else}
        {#if dialog.kind === 'correctRecharge'}
          <label><input type="checkbox" bind:checked={ready} /> Ricarica disponibile</label>
        {:else if dialog.kind === 'correctLegendary'}
          <NumberKeypad label="Usi rimanenti" min={0} max={actions.legendary?.maximum ?? 0}
            value={remaining} onchange={value => remaining = value} />
          {#if usedOptions.length}
            <label class="shell-field">Sblocca una scelta per questo giro<select bind:value={unlockAction}>
              <option value="">Mantieni i limiti individuali</option>
              {#each usedOptions as action (action.id)}<option value={action.id}>{action.name}</option>{/each}
            </select></label>
          {/if}
          {#if spentWindow}<label><input type="checkbox" bind:checked={reopenWindow} /> Ripristina l’uso in questa finestra</label>{/if}
        {:else}
          <label><input type="checkbox" bind:checked={inLair} /> La creatura è nella sua tana</label>
        {/if}
        <label class="shell-field">Motivo<input maxlength="500" required bind:value={reason} /></label>
      {/if}
      <button type="submit" class="shell-button shell-primary" disabled={writing || revision !== session.view?.active?.revision
        || (dialog.kind === 'rollRecharge' ? face === undefined : !reason.trim() || (dialog.kind === 'correctLegendary' && remaining === undefined))}>Conferma</button>
    </form>
  </CompanionDialog>
{/if}
