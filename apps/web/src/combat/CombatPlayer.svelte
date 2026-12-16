<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { campaignOverlays } from '../ui/overlay-session';
  import CompanionDialog from '../game/runtime/CompanionDialog.svelte';
  import RollResponse from '../narrative/RollResponse.svelte';
  import { read } from '../narrative/api';
  import type { Roll } from '../narrative/rolls';
  import Icon from '../ui/Icon.svelte';
  import CombatPools from './CombatPools.svelte';
  import CreatureConcentration from './CreatureConcentration.svelte';
  import CreatureFormExit from './CreatureFormExit.svelte';
  import CreatureWebs from './CreatureWebs.svelte';
  import CombatCommandStatus from './CombatCommandStatus.svelte';
  import BoundCreatureCalls from './BoundCreatureCalls.svelte';
  import SummonLifecycle from './SummonLifecycle.svelte';
  import { currentTurnNotice } from './presentation';
  import type { CombatSession } from './session.svelte';
  import './combat.css';

  let { campaignId, session, suppressed, revision }: {
    campaignId: string; session: CombatSession; suppressed: boolean; revision: number;
  } = $props();

  let expanded = $state(false);
  let rollOpen = $state(false);
  let roll = $state.raw<Roll>();
  let actorSelection = $state<string>();
  let dialogActor = $state<string>();
  let expandButton = $state<HTMLButtonElement>();
  let orderPanel = $state<HTMLDivElement>();
  const orderId = $props.id();

  const encounter = $derived(session.view?.active);
  const encounterId = $derived(encounter?.id);
  const rollId = $derived(encounter?.rollId);
  const own = $derived(encounter?.participants.filter(participant => participant.own) ?? []);
  const participant = $derived(own.find(candidate => candidate.id === (dialogActor ?? actorSelection))
    ?? own.find(candidate => candidate.turnActive === true && candidate.kind === 'character')
    ?? own.find(candidate => candidate.turnActive === true)
    ?? own.find(candidate => candidate.kind === 'character') ?? own[0]);
  const ownTurn = $derived(own.some(candidate => candidate.turnActive === true));
  const header = $derived(encounter?.phase === 'running'
    ? currentTurnNotice(encounter.participants, encounter.currentRow)
    : encounter?.phase === 'initiative' ? 'Raccolta dell’iniziativa' : 'Incontro in preparazione');
  const pending = $derived(roll?.id === rollId && (roll?.recipients.some(recipient => recipient.status === 'pending') ?? false));
  const names = $derived(new Map(encounter?.participants.map(member => [member.id, member]) ?? []));

  onMount(() => campaignOverlays.register(() => { expanded = false; rollOpen = false; dialogActor = undefined; }));

  $effect(() => {
    void encounterId;
    expanded = false;
    rollOpen = false;
    actorSelection = undefined;
    dialogActor = undefined;
  });

  async function loadRoll(withSignal?: AbortSignal) {
    const id = rollId;
    if (!id) {
      roll = undefined;
      rollOpen = false;
      return;
    }
    try {
      const current = await read<Roll>(campaignId, '/rolls/' + encodeURIComponent(id), withSignal);
      if (!withSignal?.aborted && rollId === id) roll = current;
    } catch {
      if (!withSignal?.aborted && rollId === id) { roll = undefined; rollOpen = false; }
    }
  }

  $effect(() => {
    void revision;
    void rollId;
    const controller = new AbortController();
    void loadRoll(controller.signal);
    return () => controller.abort();
  });

  async function toggleOrder() {
    expanded = !expanded;
    if (!expanded) return;
    await tick();
    const row = orderPanel?.querySelector<HTMLElement>('.current');
    if (!orderPanel || !row) return;
    orderPanel.scrollTop = row.offsetTop - orderPanel.offsetTop - Math.max(0, orderPanel.clientHeight - row.offsetHeight) / 2;
  }

  function onEscape(event: KeyboardEvent) {
    if (event.key !== 'Escape' || !expanded || !(event.target instanceof Element) || !event.target.closest('.combat-player')) return;
    expanded = false;
    expandButton?.focus();
  }
</script>

<svelte:window onkeydown={onEscape} />

{#if encounter && own.length}
  <section class="combat-player" aria-label="Combattimento" class:own-turn={ownTurn} hidden={suppressed}>
    <div class="cb-player-inner">
      <div class="cb-player-title">
        <button type="button" class="shell-button cb-expand" bind:this={expandButton}
          aria-expanded={expanded} aria-controls={orderId} onclick={toggleOrder}>
          <Icon name="mastery" size={20} />
          <span role="status">{header}</span>
          {#if encounter.round > 0}<small>Round {encounter.round}</small>{/if}
          <span class="cb-chevron" class:expanded><Icon name="chevron-right" size={19} /></span>
        </button>
        {#if pending}<button class="shell-button shell-primary cb-roll-now" type="button" onclick={() => rollOpen = true}>Tira iniziativa</button>{/if}
      </div>
      {#if expanded}
        <!-- svelte-ignore a11y_no_noninteractive_tabindex (Scrollable initiative needs keyboard focus on WebKit.) -->
        <div class="cb-player-order" id={orderId} bind:this={orderPanel} role="region" aria-label="Iniziativa visibile" tabindex="0">
          {#if encounter.rows.length}
            <ol class="cb-list" aria-label="Ordine di iniziativa">
              {#each encounter.rows as row (row.id)}
                <li class:current={row.id === encounter.currentRow}>
                  <span class="cb-initiative-total">{row.total ?? '—'}</span>
                  <span>
                    {#each row.members as id, index (id)}{@const member = names.get(id)}
                      {#if member}{index > 0 ? ' · ' : ''}{member.name}{member.health ? ' · ' + member.health : ''}
                        {#if member.conditions?.length}<small> ({member.conditions.join(', ')})</small>{/if}
                      {/if}
                    {/each}
                  </span>
                  {#if row.id === encounter.currentRow}<small>Turno corrente</small>{/if}
                </li>
              {/each}
            </ol>
          {:else}
            <p class="shell-hint">L’ordine di iniziativa non è disponibile.</p>
          {/if}
        </div>
      {/if}
      {#if encounter.phase === 'running' && participant}
        {#if own.length > 1}
          <div class="cb-pool-selection" aria-label="Partecipante controllato">
            {#each own as candidate (candidate.id)}
              <button type="button" class="shell-button" aria-pressed={candidate.id === participant.id}
                onclick={() => actorSelection = candidate.id}>{candidate.name}</button>
            {/each}
          </div>
        {/if}
        {#key participant.id}
          {#if !suppressed}
            <CombatPools {participant} {session} onDialog={open => dialogActor = open ? participant?.id : undefined} />
            <BoundCreatureCalls {encounter} {participant} {session} />
            {#if participant.kind !== 'character'}
              <CreatureConcentration {campaignId} {participant} {session} />
              <CreatureFormExit {participant} {session} />
            {/if}
            {#if participant.summonCanDismiss}<SummonLifecycle {participant} participants={own} {session} isDm={false} />{/if}
          {/if}
        {/key}
        {#each participant.help ?? [] as help (help.id)}
          <div class="cb-actions">
            <span>{help.role === 'helper' ? 'Aiuto concesso' : 'Aiuto disponibile'}{help.role === 'beneficiary' && help.helperName ? ' · ' + help.helperName : ''}</span>
            <button type="button" class="shell-button" disabled={session.busy || session.uncertain}
              onclick={() => session.command('withdrawHelp', { participantId: participant.id, helpId: help.id }, participant.economy?.revision)}>Rinuncia</button>
          </div>
        {/each}
        {#if participant.webs?.length}<CreatureWebs {participant} {session} isDm={false} />{/if}
        <CombatCommandStatus {session} />
      {/if}
    </div>
  </section>
  {#if rollOpen && !suppressed && roll && session.view}
    <CompanionDialog title="Iniziativa" onclose={() => rollOpen = false}>
      <section class="narrative cb-form">
        <RollResponse {campaignId} epoch={session.view.membershipEpoch}
          {roll} isDm={false} onUpdate={async () => { await loadRoll(); if (roll && !roll.recipients.some(recipient => recipient.status === 'pending')) rollOpen = false; }} />
      </section>
    </CompanionDialog>
  {/if}
{/if}
