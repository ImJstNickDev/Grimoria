<script lang="ts">
  import CombatCommandStatus from './CombatCommandStatus.svelte';
  import type { ClassicGrapple, CombatParticipant } from './model';
  import type { CombatSession } from './session.svelte';

  let { participant, participants, session }: {
    participant: CombatParticipant; participants: CombatParticipant[]; session: CombatSession;
  } = $props();

  type Check = NonNullable<ClassicGrapple['attempt']>['target'];
  const sources = $derived(session.view?.active?.classicGrappleSources);
  const links = $derived((participant.grapples ?? []).filter(link => link.contest));
  const eligible = $derived(participant.classicGrapple?.eligibleEffects ?? []);
  const attempt = $derived(participant.classicGrapple?.attempt);
  const holders = $derived(participants.filter(row => row.id !== participant.id && row.rowId && !row.dead));
  const action = $derived(participant.economy?.pools.some(pool => pool.id === 'action' && pool.available));
  const busy = $derived(session.busy || session.uncertain);

  let effectId = $state('');
  let holderId = $state('');
  let confirm = $state(false);
  let check = $state<'athletics' | 'acrobatics'>('athletics');
  let targetTotal = $state<number>();
  let holderTotal = $state<number>();

  function evidence(input: Check, total?: number) {
    if (input.kind === 'physicalTotal') {
      return total !== undefined && Number.isInteger(total) ? {kind: input.kind, total} : undefined;
    }
    return input.status === 'answered' && input.revision !== undefined
      ? {kind: input.kind, revision: input.revision}
      : undefined;
  }

  async function bind(event: SubmitEvent) {
    event.preventDefault();
    if (!sources || !eligible.includes(effectId) || !holders.some(row => row.id === holderId) || !confirm) return;
    if (await session.command('bindClassicGrapple', {
      participantId: participant.id, effectId, holderId, source: sources.grapple, confirm,
    }, session.view?.active?.revision)) {
      confirm = false;
      effectId = '';
      holderId = '';
    }
  }

  async function begin(link: string) {
    if (!sources || !links.some(row => row.id === link && row.canEscape) || !action || attempt) return;
    targetTotal = undefined;
    holderTotal = undefined;
    await session.command('beginClassicGrappleEscape', {
      participantId: participant.id, effectId: link, source: sources.escape, check,
    }, session.view?.active?.revision);
  }

  async function resolve(event: SubmitEvent) {
    event.preventDefault();
    if (!attempt) return;
    const target = evidence(attempt.target, targetTotal);
    const holder = evidence(attempt.holder, holderTotal);
    if (!target || !holder) return;
    if (await session.command('resolveClassicGrappleEscape', {
      participantId: participant.id, attemptId: attempt.id, target, holder,
    }, session.view?.active?.revision)) {
      targetTotal = undefined;
      holderTotal = undefined;
    }
  }
</script>

{#if eligible.length || links.length || attempt}
  <section class="cb-stat-section" aria-label="Prese con prova contrapposta">
    <h4>Prese con prova contrapposta</h4>
    <CombatCommandStatus {session} />
    {#if eligible.length && holders.length}
      <form class="cb-form" onsubmit={bind}>
        <label class="shell-field">Effetto Afferrato
          <select bind:value={effectId} required>
            <option value="">Scegli un effetto</option>
            {#each eligible as id, index (id)}
              <option value={id}>Afferrato {index + 1}</option>
            {/each}
          </select>
        </label>
        <label class="shell-field">Afferratore
          <select bind:value={holderId} required>
            <option value="">Scegli chi trattiene</option>
            {#each holders as holder (holder.id)}
              <option value={holder.id}>{holder.name}</option>
            {/each}
          </select>
        </label>
        <label><input type="checkbox" bind:checked={confirm} required /> Confermo la presa stabilita al tavolo</label>
        <button class="shell-button" disabled={busy || !effectId || !holderId || !confirm}>Associa presa</button>
      </form>
    {/if}
    {#if links.length}
      {#if !attempt && action && links.some(link => link.canEscape)}
        <label class="shell-field">Prova dell’afferrato
          <select bind:value={check}>
            <option value="athletics">Forza (Atletica)</option>
            <option value="acrobatics">Destrezza (Acrobazia)</option>
          </select>
        </label>
      {/if}
      <ul class="cb-list">
        {#each links as link (link.id)}
          <li>Afferrato da {link.holderName}
            {#if !attempt && action && link.canEscape}
              <button type="button" class="shell-button" disabled={busy} onclick={() => begin(link.id)}>Tenta la fuga</button>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
    {#if attempt}
      <form class="cb-form" onsubmit={resolve}>
        {#if attempt.target.kind === 'physicalTotal'}
          <label class="shell-field">
            Totale fisico dell’afferrato
            <input type="number" step="1" bind:value={targetTotal} required />
          </label>
        {:else}
          <p>Prova dell’afferrato · {attempt.target.status === 'answered' ? 'Risposta registrata' : 'In attesa di una risposta valida'}</p>
        {/if}
        {#if attempt.holder.kind === 'physicalTotal'}
          <label class="shell-field">
            Totale fisico di Atletica dell’afferratore
            <input type="number" step="1" bind:value={holderTotal} required />
          </label>
        {:else}
          <p>Atletica dell’afferratore · {attempt.holder.status === 'answered' ? 'Risposta registrata' : 'In attesa di una risposta valida'}</p>
        {/if}
        {#if attempt.target.kind === 'requestedRoll' || attempt.holder.kind === 'requestedRoll'}
          <button type="button" class="shell-button" disabled={busy} onclick={() => session.refresh(true)}>Aggiorna risposte</button>
        {/if}
        <button class="shell-button shell-primary"
          disabled={busy || !evidence(attempt.target, targetTotal) || !evidence(attempt.holder, holderTotal)}>
          Risolvi la prova contrapposta
        </button>
      </form>
    {/if}
  </section>
{/if}
