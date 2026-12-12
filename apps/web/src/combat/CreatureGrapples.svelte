<script lang="ts">
  import CompanionDialog from '../game/runtime/CompanionDialog.svelte';
  import CombatCommandStatus from './CombatCommandStatus.svelte';
  import type { CombatParticipant, CreatureGrapple } from './model';
  import type { CombatSession } from './session.svelte';

  let { participant, session }: { participant: CombatParticipant; session: CombatSession } = $props();
  const grapples = $derived((participant.grapples ?? []).filter((link): link is CreatureGrapple => !link.contest));
  let escape = $state<CreatureGrapple>();
  let total = $state<number>();
  let check = $state<'athletics' | 'acrobatics'>('athletics');
  let revision = $state<number>();

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!escape || total === undefined || !Number.isInteger(total) || revision !== session.view?.active?.revision) return;
    if (await session.command('escapeCreatureGrapple', { participantId: participant.id, effectId: escape.id, check, total }, revision)) {
      escape = undefined;
    }
  }
</script>

<section class="cb-stat-section" aria-label="Prese">
  <h4>Prese</h4>
  <ul class="cb-list">
    {#each grapples as grapple (grapple.id)}
      <li>Afferrato da {grapple.holderName} · CD {grapple.escapeDc}
        {#if grapple.canEscape && participant.economy?.pools.some(pool => pool.id === 'action' && pool.available)}
          <button type="button" class="shell-button" disabled={session.busy || session.uncertain}
            onclick={() => { escape = grapple; total = undefined; check = 'athletics'; revision = session.view?.active?.revision; }}>
            Registra tentativo di fuga
          </button>
        {/if}
      </li>
    {/each}
  </ul>
</section>

{#if escape}
  <CompanionDialog title="Tentativo di fuga" busy={session.busy} onclose={() => escape = undefined}>
    <CombatCommandStatus {session} onresolved={() => escape = undefined} />
    {#if revision !== session.view?.active?.revision && !session.busy}
      <p class="shell-hint">L’incontro è cambiato. Riapri il comando dallo stato aggiornato.</p>
    {/if}
    <form class="cb-form" onsubmit={submit}>
      <label class="shell-field">Prova contro CD {escape.escapeDc}
        <select bind:value={check}>
          <option value="athletics">Forza (Atletica)</option>
          <option value="acrobatics">Destrezza (Acrobazia)</option>
        </select>
      </label>
      <label class="shell-field">Totale fisico<input type="number" step="1" bind:value={total} required /></label>
      <button class="shell-button shell-primary" disabled={session.busy || session.uncertain || revision !== session.view?.active?.revision}>
        Registra esito
      </button>
    </form>
  </CompanionDialog>
{/if}
