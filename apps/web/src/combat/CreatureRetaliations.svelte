<script lang="ts">
  import { damageTypes, hpInteger } from '../game/hp-model';
  import CompanionDialog from '../game/runtime/CompanionDialog.svelte';
  import NumberKeypad from '../game/runtime/NumberKeypad.svelte';
  import CombatCommandStatus from './CombatCommandStatus.svelte';
  import FiveFeetAttestation from './FiveFeetAttestation.svelte';
  import type { CombatParticipant, CreatureRetaliation } from './model';
  import type { CombatSession } from './session.svelte';

  let { participant, participants, session }: {
    participant: CombatParticipant; participants: CombatParticipant[]; session: CombatSession;
  } = $props();

  const pending = $derived((session.view?.active?.retaliations ?? []).filter(entry => entry.sourceId === participant.id));
  const others = $derived(participants.filter(row => row.id !== participant.id && !row.dead && !row.magicSuppressedSummon?.length));
  const contactNeedsDistance = $derived(participant.creatureActions?.contactNeedsDistance === true);
  const busy = $derived(session.busy || session.uncertain);
  let contact = $state(false);
  let other = $state('');
  let withinFiveFeet = $state<boolean>();
  let selection = $state.raw<CreatureRetaliation>();
  let total = $state<number>();
  const dice = $derived(selection?.damage.dice);
  const minimum = $derived(dice ? Math.max(0, dice.count + dice.bonus) : 0);
  const maximum = $derived(dice ? Math.max(0, dice.count * dice.sides + dice.bonus) : 0);

  const validTotal = $derived(hpInteger(total, minimum) && total <= maximum);

  function close() { contact = false; selection = undefined; }
  function name(id: string) { return participants.find(row => row.id === id)?.name ?? 'Partecipante'; }
  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (busy) return;
    if (contact && other && (!contactNeedsDistance || withinFiveFeet !== undefined)) {
      if (await session.command('attestCreatureContact', {participantId: participant.id, otherParticipantId: other, withinFiveFeet})) close();
    } else if (selection && validTotal) {
      if (await session.command('resolveRetaliation', {participantId: participant.id, retaliationId: selection.id, total})) close();
    }
  }
</script>

{#if (participant.creatureActions?.canAttestContact && others.length > 0) || pending.length}
  <section class="cb-rule-group" aria-label="Rappresaglie">
    {#if participant.creatureActions?.canAttestContact && others.length > 0}
      <button type="button" class="shell-button" disabled={busy}
        onclick={() => { other = ''; withinFiveFeet = undefined; contact = true; }}>Registra contatto</button>
    {/if}
    {#each pending as entry (entry.id)}
      <button type="button" class="shell-button" disabled={busy}
        onclick={() => { total = undefined; selection = entry; }}>{entry.title} · {name(entry.targetId)}</button>
    {/each}
  </section>
{/if}

{#if contact || selection}
  <CompanionDialog title={contact ? 'Registra contatto' : 'Danno di rappresaglia'} busy={session.busy} onclose={close}>
    <CombatCommandStatus {session} onresolved={close} />
    <form class="cb-form" onsubmit={submit}>
      {#if contact}
        <p>{participant.name}</p>
        <label class="shell-field">Chi ha toccato la creatura
          <select required bind:value={other}>
            <option value="">Scegli un partecipante</option>
            {#each others as row (row.id)}<option value={row.id}>{row.name}</option>{/each}
          </select>
        </label>
        {#if contactNeedsDistance}<FiveFeetAttestation bind:value={withinFiveFeet} />{/if}
        <button class="shell-button shell-primary" disabled={busy || !other || (contactNeedsDistance && withinFiveFeet === undefined)}>Registra</button>
      {:else if selection && dice}
        <p>{selection.title} · {name(selection.targetId)}</p>
        <NumberKeypad label={`Totale fisico · ${dice.count}d${dice.sides}${dice.bonus ? (dice.bonus > 0 ? '+' : '') + dice.bonus : ''} · ${damageTypes[selection.damage.type]}`}
          min={minimum} max={maximum} value={total} onchange={value => total = value} />
        <button class="shell-button shell-primary" disabled={busy || !validTotal}>Registra il totale</button>
      {/if}
    </form>
  </CompanionDialog>
{/if}
