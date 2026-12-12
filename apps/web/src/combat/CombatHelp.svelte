<script lang="ts">
  import { skillLabels } from '../builder/labels';
  import CompanionDialog from '../game/runtime/CompanionDialog.svelte';
  import ToolReference, { toolCheck, type ToolOption } from '../narrative/ToolReference.svelte';
  import CombatCommandStatus from './CombatCommandStatus.svelte';
  import type { CombatParticipant, Encounter, HelpScope } from './model';
  import type { CombatSession } from './session.svelte';

  let { campaignId, encounter, participant, session }: {
    campaignId: string; encounter: Encounter; participant: CombatParticipant; session: CombatSession;
  } = $props();
  let open = $state(false);
  let revision = $state<number>();
  let sourceIndex = $state(0);
  let kind = $state<HelpScope['kind']>('task');
  let task = $state('');
  let tool = $state('');
  let selectedTool = $state.raw<ToolOption>();
  let skill = $state('perception');
  let target = $state('');
  let ally = $state('');
  let allies = $state<string[]>([]);
  let secret = $state(false);
  let confirm = $state(false);
  const writing = $derived(session.busy || session.uncertain);
  const sources = $derived(encounter.helpSources ?? []);
  const source = $derived(sources[sourceIndex]);
  const characters = $derived(encounter.participants.filter(p => p.characterId && p.id !== participant.id));
  const targets = $derived(encounter.participants.filter(p => p.id !== participant.id));
  const multiple = $derived(kind === 'attack' && source?.rule.attack === 'firstAlly');
  const canGrant = $derived(encounter.phase === 'running' && !encounter.legendaryWindow && sources.length && characters.length
    && participant.economy?.pools?.some(pool => pool.id === 'action' && pool.available));
  const existing = $derived(encounter.help?.filter(h => h.helper === participant.id || h.allies.includes(participant.id)) ?? []);
  const ready = $derived(confirm && (multiple ? allies.some(id => id !== target) : ally && (kind !== 'attack' || ally !== target))
    && (kind === 'attack' ? target : kind === 'task' ? task.trim() : kind === 'tool' ? selectedTool || tool.trim() : skill));

  function select(index: number) {
    sourceIndex = index;
    kind = sources[index]?.rule.check === 'task' ? 'task' : 'skill';
    confirm = false;
  }
  function show() {
    select(0);
    ally = '';
    allies = [];
    task = '';
    tool = '';
    selectedTool = undefined;
    target = '';
    secret = false;
    revision = encounter.revision;
    open = true;
  }
  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!source || !ready || revision !== encounter.revision) return;
    const scope = kind === 'task' ? { kind, task: task.trim() } : kind === 'skill' ? { kind, stat: 'skill.' + skill }
      : kind === 'tool' ? (selectedTool ? toolCheck(selectedTool) : { kind, tool: tool.trim() }) : { kind, target };
    const sent = await session.command('grantHelp', {
      participantId: participant.id,
      source: { entryId: source.entryId, releaseId: source.releaseId, revision: source.revision },
      allies: multiple ? allies.filter(id => id !== target) : [ally], scope, secret, confirm,
    }, revision);
    if (sent) open = false;
  }
</script>

{#if canGrant || existing.length}
  <section class="cb-stat-section" aria-label="Aiutare">
    <h4>Aiutare</h4>
    {#if canGrant}<button type="button" class="shell-button" disabled={writing} onclick={show}>Registra Aiutare</button>{/if}
    <ul class="cb-list">
      {#each existing as help (help.id)}
        <li class="cb-actions">
          <span>{help.helper === participant.id ? 'Aiuto concesso' : 'Aiuto ricevuto'}{help.secret ? ' · Riservato' : ''}</span>
          <button type="button" class="shell-button" disabled={writing}
            onclick={() => session.command('withdrawHelp', { participantId: participant.id, helpId: help.id })}>Ritira</button>
        </li>
      {/each}
    </ul>
  </section>
{/if}

{#if open}
  <CompanionDialog title="Aiutare" busy={session.busy} onclose={() => open = false}>
    <CombatCommandStatus {session} onresolved={() => open = false} />
    {#if revision !== encounter.revision && !writing}<p class="shell-hint">L’incontro è cambiato. Riapri Aiutare per usare lo stato aggiornato.</p>{/if}
    <form class="cb-form" onsubmit={submit}>
      {#if sources.length > 1}
        <label class="shell-field">Fonte<select value={sourceIndex} onchange={event => select(Number(event.currentTarget.value))}>
          {#each sources as candidate, index (candidate.releaseId + candidate.entryId)}
            <option value={index}>{candidate.name} · {candidate.edition}</option>
          {/each}
        </select></label>
      {/if}
      <label class="shell-field">Tiro da aiutare<select bind:value={kind}>
        {#if source?.rule.check === 'task'}<option value="task">Prova per un compito</option>
        {:else}<option value="skill">Prova di abilità</option><option value="tool">Prova con uno strumento</option>{/if}
        <option value="attack">Tiro per colpire</option>
      </select></label>
      {#if kind === 'attack'}
        <label class="shell-field">Avversario da distrarre<select bind:value={target} required>
          <option value="">Seleziona un avversario</option>
          {#each targets as candidate (candidate.id)}<option value={candidate.id}>{candidate.name}</option>{/each}
        </select></label>
      {/if}
      {#if multiple}
        <fieldset><legend>Alleati che possono approfittare della distrazione</legend>
          {#each characters.filter(p => p.id !== target) as candidate (candidate.id)}
            <label><input type="checkbox" bind:group={allies} value={candidate.id} /> {candidate.name}</label>
          {/each}
        </fieldset>
      {:else}
        <label class="shell-field">Alleato<select bind:value={ally} required>
          <option value="">Seleziona un alleato</option>
          {#each characters.filter(p => kind !== 'attack' || p.id !== target) as candidate (candidate.id)}<option value={candidate.id}>{candidate.name}</option>{/each}
        </select></label>
      {/if}
      {#if kind === 'task'}
        <label class="shell-field">Compito<input required maxlength="140" bind:value={task} /></label>
      {:else if kind === 'skill'}
        <label class="shell-field">Abilità<select bind:value={skill}>
          {#each skillLabels as [key, , name]}<option value={key}>{name}</option>{/each}
        </select></label>
      {:else if kind === 'tool'}
        <ToolReference {campaignId} bind:selected={selectedTool} />
        {#if !selectedTool}<label class="shell-field">Strumento<input required maxlength="125" bind:value={tool} /></label>{/if}
      {/if}
      <label><input type="checkbox" bind:checked={secret} /> Aiuto riservato ai partecipanti coinvolti</label>
      <label><input type="checkbox" bind:checked={confirm} /> {kind === 'attack' ? 'L’avversario è entro 5 piedi da chi aiuta.'
        : kind === 'task' ? 'Chi aiuta può contribuire al compito.' : 'Chi aiuta ha la competenza e può contribuire alla prova.'}</label>
      <p class="shell-hint">L’aiuto costa un’azione e dura fino all’inizio del prossimo turno di {participant.name}.</p>
      <button type="submit" class="shell-button shell-primary" disabled={writing || !ready || revision !== encounter.revision}>Conferma Aiutare</button>
    </form>
  </CompanionDialog>
{/if}
