<script lang="ts">
  import CompanionDialog from '../game/runtime/CompanionDialog.svelte';
  import CombatCommandStatus from './CombatCommandStatus.svelte';
  import type { CombatParticipant, Encounter, ItemConditionCleansing } from './model';
  import type { CombatSession } from './session.svelte';

  let { encounter, participant, session }: {
    encounter: Encounter; participant: CombatParticipant; session: CombatSession;
  } = $props();
  let source = $state<ItemConditionCleansing>();
  let revision = $state<number>();
  let sheetRevision = $state<number>();
  let targetId = $state('');
  let effectId = $state('');
  let distanceFeet = $state<number>();
  let attested = $state(false);

  const ready = $derived(encounter.itemConditionCleansing?.filter(item => item.participantId === participant.id) ?? []);
  const eligible = $derived(encounter.participants.flatMap(member => {
    if (!source || member.dead || member.magicSuppressedSummon?.length
      || (!source.profile.allowSelf && member.id === participant.id)) return [];
    const conditions = (member.effects ?? []).filter(effect => effect.cleansableCondition
      && source?.profile.conditions.includes(effect.cleansableCondition));
    return conditions.length ? [{ member, conditions }] : [];
  }));
  const target = $derived(eligible.find(candidate => candidate.member.id === targetId));
  const busy = $derived(session.busy || session.uncertain);
  const stale = $derived(revision !== encounter.revision || (!!effectId && sheetRevision !== target?.member.sheetRevision));
  const valid = $derived(source && attested && target?.conditions.some(effect => effect.id === effectId)
    && distanceFeet !== undefined && Number.isInteger(distanceFeet) && distanceFeet >= 0
    && distanceFeet <= source.profile.rangeFeet);

  function open(item: ItemConditionCleansing) {
    source = item;
    revision = encounter.revision;
    sheetRevision = undefined;
    targetId = '';
    effectId = '';
    distanceFeet = undefined;
    attested = false;
  }
  function close() { source = undefined; }
  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!source || !valid || stale || busy) return;
    if (await session.command('cleanseItemCondition', {
      participantId: participant.id, itemId: source.itemId, itemRevision: source.itemRevision,
      targetId, effectId, expectedSheetRevision: sheetRevision, distanceFeet,
      visibleTarget: true, presence: source.presence,
    }, revision)) close();
  }
</script>

{#if ready.length}
  <section class="cb-stat-section" aria-label="Rimozione di condizioni">
    <h4>Rimozione di condizioni</h4>
    <ul class="cb-list">
      {#each ready as item (item.itemId)}
        <li class="cb-actions"><span>{item.name}</span>
          <button type="button" class="shell-button" disabled={busy} onclick={() => open(item)}>Scegli una condizione</button>
        </li>
      {/each}
    </ul>
  </section>
{/if}

{#if source}
  <CompanionDialog title="Rimuovi una condizione" busy={session.busy} onclose={close}>
    <CombatCommandStatus {session} onresolved={close} />
    <p>{source.name} · {source.profile.timing === 'action' ? 'Azione' : 'Azione bonus'}</p>
    {#if stale && !busy}<p class="shell-hint">La selezione è cambiata. Riapri la proprietà per usare lo stato aggiornato.</p>{/if}
    {#if source.profile.diseaseAtTable}<p class="shell-hint">Le malattie si risolvono al tavolo.</p>{/if}
    {#if eligible.length}
      <form class="cb-form" onsubmit={submit}>
        <label class="shell-field">Bersaglio<select value={targetId} required onchange={event => {
          targetId = event.currentTarget.value; effectId = '';
        }}>
          <option value="">Seleziona un partecipante</option>
          {#each eligible as candidate (candidate.member.id)}<option value={candidate.member.id}>{candidate.member.name}</option>{/each}
        </select></label>
        {#if target}
          <label class="shell-field">Condizione<select value={effectId} required onchange={event => {
            effectId = event.currentTarget.value; sheetRevision = target?.member.sheetRevision;
          }}>
            <option value="">Seleziona la condizione</option>
            {#each target.conditions as effect (effect.id)}
              <option value={effect.id}>{effect.name}{effect.source ? ` · ${effect.source}` : ''}</option>
            {/each}
          </select></label>
        {/if}
        <label class="shell-field">Distanza in piedi<input type="number" min="0" max={source.profile.rangeFeet} step="1" bind:value={distanceFeet} required /></label>
        <label><input type="checkbox" bind:checked={attested} /> Confermo che il portatore vede il bersaglio e {source.presence === 'held' ? 'impugna' : 'indossa'} l’oggetto.</label>
        <button type="submit" class="shell-button" disabled={!valid || stale || busy}>Rimuovi la condizione</button>
      </form>
    {:else}
      <p class="shell-hint">I partecipanti presenti non hanno condizioni rimovibili con questa proprietà.</p>
    {/if}
  </CompanionDialog>
{/if}
