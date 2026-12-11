<script lang="ts">
  import { damageTypes, hpInteger } from '../game/hp-model';
  import { signed } from '../game/runtime/model';
  import CompanionDialog from '../game/runtime/CompanionDialog.svelte';
  import NumberKeypad from '../game/runtime/NumberKeypad.svelte';
  import CombatCommandStatus from './CombatCommandStatus.svelte';
  import { movementText } from './presentation';
  import type { CombatParticipant, CreatureHitReaction } from './model';
  import type { CombatSession } from './session.svelte';

  let { participantId, participants, session }: {
    participantId: string; participants: CombatParticipant[]; session: CombatSession;
  } = $props();

  const pending = $derived((session.view?.active?.hitReactions ?? []).filter(entry => entry.sourceId === participantId));
  const busy = $derived(session.busy || session.uncertain);
  let selected = $state.raw<CreatureHitReaction>();
  let revision = $state<number>();
  let choice = $state<number>();
  let first = $state<number>();
  let second = $state<number>();
  let outcome = $state('');
  let withinReach = $state(false);
  let damage = $state<(number | undefined)[]>([]);
  const attack = $derived(selected?.attacks.find(entry => entry.index === choice));
  const reach = $derived(selected?.triggerReachFeet ?? attack?.reachFeet);
  const twoDice = $derived(!!attack && attack.rollMode !== 'normal');
  const natural = $derived(first === undefined || (twoDice && second === undefined) ? undefined
    : !twoDice ? first
      : attack?.rollMode === 'advantage' ? Math.max(first, second!) : Math.min(first, second!));
  const hit = $derived(natural !== 1 && (natural === 20 || outcome === 'hit' || outcome === 'critical'));
  const critical = $derived(hit && (natural === 20 || attack?.criticalOnHit || outcome === 'critical'));
  const limits = $derived((attack?.damage ?? []).map(({type, dice}) => {
    const count = dice.count * (critical ? 2 : 1);
    return { type, count, sides: dice.sides, bonus: dice.bonus,
      minimum: Math.max(0, count + dice.bonus), maximum: Math.max(0, count * dice.sides + dice.bonus) };
  }));
  const stale = $derived(!!selected && (revision !== session.view?.active?.revision
    || !pending.some(entry => entry.id === selected?.id && entry.canUse)));
  const ready = $derived(!!attack?.withinReach && (!attack.requiresReachConfirmation || withinReach)
    && hpInteger(first, 1) && first <= 20 && (!twoDice || (hpInteger(second, 1) && second <= 20))
    && (natural === 1 || natural === 20 || !!outcome)
    && (!hit || limits.every((part, index) => {
      const total = damage[index];
      return hpInteger(total, part.minimum) && total <= part.maximum;
    })));

  function name(id: string) { return participants.find(row => row.id === id)?.name ?? 'Partecipante'; }

  function resetRoll() {
    first = undefined; second = undefined; outcome = ''; withinReach = false; damage = [];
  }

  function open(entry: CreatureHitReaction) {
    selected = entry;
    revision = session.view?.active?.revision;
    const available = entry.attacks.filter(attack => attack.withinReach);
    choice = available.length === 1 ? available[0].index : undefined;
    resetRoll();
  }

  function close() { selected = undefined; }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!selected || !attack || busy || stale || !ready) return;
    if (await session.command('resolveHitReaction', {
      participantId, reactionId: selected.id, choice: attack.index,
      dice: twoDice ? [first, second] : [first], hit, critical,
      damage: hit ? limits.map((_, index) => damage[index]) : [],
      targetWithinReach: attack.requiresReachConfirmation ? withinReach : undefined,
    }, revision)) close();
  }
</script>

{#if pending.length}
  <section class="cb-rule-group" aria-label="Reazioni al colpo">
    {#each pending as entry (entry.id)}
      <button type="button" class="shell-button" disabled={busy || !entry.canUse}
        onclick={() => open(entry)}>{entry.name} · {name(entry.targetId)}</button>
    {/each}
  </section>
{/if}

{#if selected}
  <CompanionDialog title={selected.name} busy={session.busy} onclose={close}>
    <CombatCommandStatus {session} onresolved={close} />
    {#if stale && !busy}<p class="shell-hint">La finestra della reazione è cambiata.</p>{/if}
    <form class="cb-form" onsubmit={submit}>
      <p>Bersaglio · {name(selected.targetId)}</p>
      {#if selected.attacks.length > 1}
        <label class="shell-field">Attacco
          <select bind:value={choice} onchange={resetRoll}>
            <option value={undefined}>Scegli un attacco</option>
            {#each selected.attacks as option (option.index)}
              <option value={option.index} disabled={!option.withinReach}>{option.name}</option>
            {/each}
          </select>
        </label>
      {/if}
      {#if attack}
        <p>{attack.name} · {signed(attack.modifier)} al tiro per colpire
          {attack.rollMode === 'advantage' ? ' · Vantaggio' : attack.rollMode === 'disadvantage' ? ' · Svantaggio' : ''}</p>
        {#if attack.requiresReachConfirmation && reach !== undefined}
          <label><input type="checkbox" bind:checked={withinReach} />
            Al momento del colpo il bersaglio era entro {movementText(reach)}</label>
        {/if}
        <NumberKeypad label={twoDice ? 'Primo d20 fisico' : 'Faccia del d20 fisico'}
          min={1} max={20} value={first} onchange={value => first = value} />
        {#if twoDice}
          <NumberKeypad label="Secondo d20 fisico" min={1} max={20} value={second} onchange={value => second = value} />
        {/if}
        {#if natural !== undefined}
          {#if natural === 1 || natural === 20}
            <p>{natural === 1 ? 'Mancato' : 'Colpo critico'}</p>
          {:else}
            <label class="shell-field">Esito al tavolo
              <select bind:value={outcome}>
                <option value="">Scegli l’esito</option>
                <option value="miss">Mancato</option><option value="hit">Colpito</option>
                <option value="critical">Colpo critico</option>
              </select>
            </label>
          {/if}
        {/if}
        {#if hit}
          {#each limits as part, index}
            <NumberKeypad label={damageTypes[part.type] + ' · ' + part.count + 'd' + part.sides + (part.bonus ? signed(part.bonus) : '')}
              min={part.minimum} max={part.maximum} value={damage[index]} onchange={value => damage[index] = value} />
          {/each}
        {/if}
      {/if}
      <button class="shell-button shell-primary" disabled={busy || stale || !ready}>Registra reazione</button>
    </form>
  </CompanionDialog>
{/if}
