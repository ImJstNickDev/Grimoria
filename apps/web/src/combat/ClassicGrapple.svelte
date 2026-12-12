<script lang="ts">
  import CombatCommandStatus from './CombatCommandStatus.svelte';
  import type { ClassicGrapple, ClassicGrappleLink, ClassicGrappleSource, CombatParticipant } from './model';
  import type { CombatSession } from './session.svelte';

  let { participant, participants, session }: {
    participant: CombatParticipant; participants: CombatParticipant[]; session: CombatSession;
  } = $props();

  type Check = NonNullable<ClassicGrapple['attempt']>['target'];
  const profiles = $derived(session.view?.active?.classicGrappleSources ?? []);
  const links = $derived((participant.grapples ?? []).filter((link): link is ClassicGrappleLink => link.contest === true));
  const eligible = $derived(participant.classicGrapple?.eligible ?? []);
  const attempt = $derived(participant.classicGrapple?.attempt);
  const holders = $derived(participants.filter(row => row.id !== participant.id && row.rowId && !row.dead));
  const action = $derived(participant.economy?.pools.some(pool => pool.id === 'action' && pool.available));
  const busy = $derived(session.busy || session.uncertain);

  let binding = $state('');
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

  function same(a: ClassicGrappleSource, b: ClassicGrappleSource) {
    return a.entryId === b.entryId && a.releaseId === b.releaseId && a.revision === b.revision;
  }

  function optionId(effect: typeof eligible[number]) {
    return `${effect.effectId}/${effect.escape.releaseId}/${effect.escape.entryId}/${effect.escape.revision}`;
  }

  async function bind(event: SubmitEvent) {
    event.preventDefault();
    const effect = eligible.find(row => optionId(row) === binding);
    const profile = effect && profiles.find(row => same(row.escape, effect.escape));
    if (!effect || !profile || !holders.some(row => row.id === holderId) || !confirm) return;
    if (await session.command('bindClassicGrapple', {
      participantId: participant.id, effectId: effect.effectId, holderId,
      source: profile.grapple, escapeSource: profile.escape, confirm,
    }, session.view?.active?.revision)) {
      confirm = false;
      binding = '';
      holderId = '';
    }
  }

  async function begin(id: string) {
    const link = links.find(row => row.id === id && row.canEscape);
    if (!link || !action || attempt || !profiles.some(row => same(row.escape, link.escapeSource))) return;
    targetTotal = undefined;
    holderTotal = undefined;
    await session.command('beginClassicGrappleEscape', {
      participantId: participant.id, effectId: link.id, source: link.escapeSource, check,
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
          <select bind:value={binding} required>
            <option value="">Scegli un effetto</option>
            {#each eligible as effect (optionId(effect))}
              {@const name = participant.effects?.find(row => row.id === effect.effectId)?.name}
              {@const profile = profiles.find(row => same(row.escape, effect.escape))}
              <option value={optionId(effect)}>{name ?? 'Afferrato'} · {profile?.name}</option>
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
        <button class="shell-button" disabled={busy || !binding || !holderId || !confirm}>Associa presa</button>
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
            {#if !attempt && action && link.canEscape && profiles.some(row => same(row.escape, link.escapeSource))}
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
