<script lang="ts">
  import {rewardLabel} from '../../game/inventory/api';
  import { tick } from 'svelte';
  import Icon from '../../ui/Icon.svelte';
  import { commandWriter } from '../api';
  import EnginePlayer from './EnginePlayer.svelte';
  import DocumentReader from '../DocumentReader.svelte';
  import RunIntervention from './RunIntervention.svelte';
  import { engineMessage, statusLabels, type Run, type RunAction } from './engine-api';
  import type { Option } from './graph';
  let { campaignId, epoch, runs, onUpdate, simulation = false, focusId, onEarlier, earlierBusy = false, earlierError = '' }: {
    campaignId: string; epoch: string; runs: Run[]; onUpdate: () => void; simulation?: boolean; focusId?: string;
    onEarlier?: () => Promise<void>; earlierBusy?: boolean; earlierError?: string;
  } = $props();
  const write = commandWriter();
  let graphFor = $state('');
  let graphModule = $state<typeof import('./studio/RunGraph.svelte')>();
  $effect(() => { if (graphFor && !graphModule) import('./studio/RunGraph.svelte').then(component => graphModule = component); });
  const resolutionLabels: Record<string, string> = { tie: 'Votazione in parità', insufficientVotes: 'Voti validi insufficienti', insufficientParticipants: 'Quorum di partecipazione insufficiente', timeout: 'Tempo scaduto' };
  const waitingLabels: Record<string, string> = { dm: 'Conferma del Dungeon Master', prompt: 'Risposte', reveal: 'Rivelazione', roll: 'Tiri fisici', sequence: 'Riproduzione', effect: 'Conseguenza in corso', duration: 'Timer', event: 'Segnale', condition: 'Condizione', sync: 'Ricongiungimento' };
  const available = $derived(runs.filter((run) => !!run.simulation === simulation));
  let expanded = $state(false), outcomes = $state<Record<string, string>>({});
  let selected = $state(''), participant = $state(''), failure = $state(''), busy = $state(false), signal = $state('');
  let panel = $state<HTMLElement>();
  let lastFocusId: string | undefined;
  $effect(() => {
    if (focusId && focusId !== lastFocusId && available.some((item) => item.id === focusId)) {
      lastFocusId = focusId;
      selected = focusId;
    }
  });
  const run = $derived(available.find((item) => item.id === selected));
  const actors = $derived(run?.participants ?? []);
  const activeActor = $derived(actors.find((item) => item.participantId === participant) ?? actors[0]);
  const preview = $derived(run?.previews?.find((item) => item.participantId === activeActor?.participantId) ?? activeActor?.view);
  const simulatedProgram = $derived(run?.effects?.find((effect) => ['publish', 'endProgram'].includes(effect.kind) && effect.recipients.includes(activeActor?.participantId ?? '')));
  const running = $derived(run?.status === 'running');
  const visible = $derived(expanded ? available : available.slice(0, 4));
  const active = $derived(running || run?.status === 'paused' || run?.status === 'failed');
  function name(id: string) {
    return run?.recipients?.find((item) => item.participantId === id)?.name ?? actors.find((item) => item.participantId === id)?.name ?? (simulation ? 'Giocatore di prova ' + (actors.findIndex((item) => item.participantId === id) + 1) : 'Partecipante');
  }
  function waiting(value: unknown): string {
    if (typeof value === 'string') return value;
    if (value && typeof value === 'object' && 'type' in value) return String(value.type ?? '');
    return '';
  }
  function display(value: unknown, options: Option[] = []): string {
    if (Array.isArray(value)) return value.map((item) => display(item, options)).join(', ');
    if (value && typeof value === 'object' && 'status' in value) {
      if (value.status === 'abstained') return 'Astensione';
      if (value.status === 'declined') return 'Rifiuto';
      return display('value' in value ? value.value : undefined, options);
    }
    if (value === true) return 'Confermata';
    if (value === false) return 'Falso';
    return options.find((option) => option.id === value)?.label ?? String(value ?? '');
  }
  async function act(action: RunAction['action'], details: Omit<RunAction, 'action'> = {}) {
    if (!run || busy) return;
    if (action === 'cancelInteraction' && !window.confirm('Annullare l’interazione per il suo pubblico?')) return;
    if (action === 'cancel' && !window.confirm(simulation ? 'Interrompere questa simulazione?' : 'Interrompere l’esperienza per tutti i destinatari?')) return;
    if (action === 'revoke' && details.participantId && !window.confirm('Revocare l’esperienza per ' + name(details.participantId) + '?')) return;
    busy = true;
    failure = '';
    try {
      await write(campaignId, '/engine/runs/' + encodeURIComponent(run.id), 'PUT', epoch, { action, ...details, expectedRevision: run.revision });
    } catch (error) {
      failure = engineMessage(error);
    } finally {
      busy = false;
      onUpdate();
    }
  }
  async function open(id: string) {
    selected = selected === id ? '' : id;
    failure = '';
    signal = '';
    participant = '';
    await tick();
    panel?.focus({ preventScroll: true });
  }
</script>

{#if available.length || (!simulation && onEarlier)}
  <section class="ne-monitor" aria-label={simulation ? 'Simulazione privata' : 'Regia delle esperienze'}>
    {#if !simulation}
      <header class="ne-monitor-heading"><span class="ne-block-glyph" data-category="control"><Icon name="radio" size={21} /></span><div><h3>Esperienze in regia</h3><p>Controlla i passaggi in corso e le risposte del tavolo.</p></div></header>
      <div class="ne-run-index">
        {#each visible as item (item.id)}
          <button type="button" disabled={busy} aria-expanded={item.id === selected} onclick={() => open(item.id)}>
            <span class="ne-run-title">{item.title}</span><span class="ne-status" data-status={item.status}>{statusLabels[item.status ?? 'running']}</span><Icon name="chevron-right" size={17} />
          </button>
        {/each}
      </div>
      {#if available.length > 4}<button type="button" class="n-link ne-show-runs" aria-expanded={expanded} onclick={() => expanded = !expanded}>{expanded ? 'Mostra solo le più recenti' : (onEarlier ? 'Mostra le esecuzioni caricate (' : 'Mostra tutte le esecuzioni (') + available.length + ')'}</button>{/if}
      {#if onEarlier}<button type="button" class="n-link ne-show-runs" disabled={earlierBusy} onclick={() => { expanded = true; void onEarlier?.(); }}>{earlierBusy ? 'Caricamento…' : 'Esecuzioni precedenti'}</button>{/if}
      {#if earlierError}<p class="campaign-problem" role="alert">{earlierError}</p>{/if}
    {/if}
    {#if run}
      <div class="ne-run-detail" tabindex="-1" bind:this={panel}>
        <header class="ne-run-heading"><div><p class="ne-kicker">{simulation ? 'Simulazione privata' : 'Esecuzione'}</p><h3>{run.title}</h3></div><span class="ne-status" data-status={run.status}>{statusLabels[run.status ?? 'running']}</span></header>
        {#if run.error}<p class="campaign-problem" role="alert">{typeof run.error === 'string' ? run.error : run.error.message}</p>{/if}
        {#if run.pauseReason === 'authorization_revoked'}<p class="ne-interaction-info">L’autorità del Dungeon Master che conduceva l’esperienza è stata revocata. Un Dungeon Master autorizzato può assumerne la conduzione.</p>{/if}
        {#if run.sourceRevision}<details class="ne-run-reference"><summary>Revisione utilizzata</summary><code>{run.sourceRevision}</code></details>{/if}
        <div class="ne-run-controls">
          {#if running}<button type="button" disabled={busy} onclick={() => act('pause')}>Metti in pausa</button>{/if}
          {#if run.status === 'paused'}<button type="button" class="n-primary" disabled={busy} onclick={() => act('resume')}>{run.pauseReason === 'authorization_revoked' ? 'Assumi la conduzione e riprendi' : 'Riprendi'}</button>{/if}
          {#if active}<button type="button" disabled={busy} onclick={() => act('cancel')}>Interrompi</button>{/if}
          {#if run.nextWakeAtMs}<span class="ne-clock"><Icon name="activity" size={16} />{new Date(run.nextWakeAtMs).toLocaleTimeString('it')}</span>{/if}
        </div>
        <button type="button" class="n-link" aria-expanded={graphFor === run.id} onclick={() => graphFor = graphFor === run.id ? '' : run.id}><Icon name="activity" size={17} />{graphFor === run.id ? 'Chiudi grafo' : 'Osserva il grafo'}</button>
        {#if graphFor === run.id && graphModule}<graphModule.default {campaignId} {run}/>{/if}
        {#if run.paths?.length}
          <ul class="ne-paths">
            {#each run.paths as path (path.id)}
              {@const stage = waiting(path.waiting)}
              {@const interaction = actors.find((actor) => actor.view.interaction?.activationId === path.activationId)?.view.interaction}
              {@const options = path.options ?? interaction?.options}
              {@const kind = path.kind ?? interaction?.kind}
              <li><div class="ne-path-title"><strong>{path.title || interaction?.title || waitingLabels[stage] || (stage === 'ended' ? 'Percorso concluso' : 'Passaggio in corso')}</strong>{#if (interaction || path.title) && stage}<small>{waitingLabels[stage]}</small>{/if}</div>
                <small>{path.participants.map(name).join(' · ')}{path.dc ? ' · CD ' + path.dc : ''}{path.deadlineAtMs ? ' · Fino alle ' + new Date(path.deadlineAtMs).toLocaleTimeString('it') : ''}</small>
                {#if path.resolutionReason}<p class="ne-interaction-info">{resolutionLabels[path.resolutionReason] ?? 'Esito in attesa di conferma'}</p>{/if}
                <div class="ne-path-controls">
                  {#if path.activationId && stage === 'reveal' && (path.mode ?? interaction?.mode) === 'dm' && running}<button type="button" class="n-primary" disabled={busy} onclick={() => act('reveal', { activationId: path.activationId })}>Rivela</button>{/if}
                  {#if path.activationId && stage === 'prompt' && running}
                    <button type="button" disabled={busy} onclick={() => act('close', { activationId: path.activationId })}>Chiudi risposte</button>
                    {#if kind === 'vote' && options?.length}
                      {@const activation = path.activationId}
                      <div class="ne-select-outcome"><label>Esito scelto dal Dungeon Master<select aria-label="Esito scelto dal Dungeon Master" disabled={busy} value={outcomes[activation] ?? ''} onchange={(event) => outcomes[activation] = event.currentTarget.value}><option value="">Scegli un esito</option>{#each options as option (option.id)}<option value={option.id}>{option.label}</option>{/each}</select></label><button type="button" disabled={busy || !outcomes[activation]} onclick={() => act('close', { activationId: activation, value: outcomes[activation] })}>Conferma esito</button></div>
                    {/if}
                    <button type="button" disabled={busy} onclick={() => act('cancelInteraction', { activationId: path.activationId })}>Annulla richiesta</button>
                  {/if}
                  {#if path.activationId && stage === 'roll' && path.awaitingConfirmation && running}
                    <p class="ne-interaction-info">Totale {path.total}{path.suggestedOutcome ? ' · ' + (path.suggestedOutcome === 'success' ? 'Successo suggerito' : 'Fallimento suggerito') : ''}</p>
                    <button type="button" class="n-primary" disabled={busy} onclick={() => act('close', { activationId: path.activationId })}>Conferma tiro</button>
                    <button type="button" disabled={busy} onclick={() => act('close', { activationId: path.activationId, value: 'success' })}>Prosegui come successo</button>
                    <button type="button" disabled={busy} onclick={() => act('close', { activationId: path.activationId, value: 'failure' })}>Prosegui come fallimento</button>
                  {/if}
                  {#if path.activationId && stage === 'dm' && running}<button type="button" class="n-primary" disabled={busy} onclick={() => act('continue', { activationId: path.activationId })}>Prosegui</button>{/if}
                  {#if path.event && running}<button type="button" disabled={busy} onclick={() => act('signal', { value: path.event })}>Invia segnale «{path.event}»</button>{/if}
                  {#if path.activationId && stage === 'sequence' && simulation && running}<button type="button" disabled={busy} onclick={() => act('sequenceResult', { activationId: path.activationId, value: 'finished' })}>Simula la fine della riproduzione</button><button type="button" disabled={busy} onclick={() => act('sequenceResult', { activationId: path.activationId, value: 'interrupted' })}>Simula interruzione</button>{/if}
                  {#if path.activationId && path.error}<button type="button" disabled={busy} onclick={() => act('retry', { activationId: path.activationId })}>Riprova il passaggio</button>{#if path.errorCode === 'program_conflict'}<button type="button" disabled={busy} onclick={() => act('reclaim', { activationId: path.activationId })}>Riprendi il controllo della Diretta</button>{/if}<p role="alert" class="campaign-problem">{path.error}</p>{/if}
                </div>
                {#if path.responses && Object.keys(path.responses).length}<dl class="ne-monitor-responses">{#each Object.entries(path.responses) as [id, value]}<div><dt>{name(id)}</dt><dd>{display(value, options)}</dd></div>{/each}</dl>{/if}
                {#if (running || run.status === 'paused') && (stage === 'prompt' || stage === 'condition')}<RunIntervention {campaignId} {path} participantName={name} {busy} onAction={act} />{/if}
              </li>
            {/each}
          </ul>
        {/if}
        {#if run.paths?.some((path) => waiting(path.waiting) === 'event' && !path.event) && running}
          <form class="ne-signal" onsubmit={(event) => { event.preventDefault(); if (signal.trim()) void act('signal', { value: signal.trim() }); }}>
            <label>Nome del segnale<input bind:value={signal} maxlength="80" /></label><button type="submit" disabled={busy || !signal.trim()}>Invia segnale</button>
          </form>
        {/if}
        {#if simulation && activeActor && preview}
          {#if actors.length > 1}<label>Punto di vista<select aria-label="Punto di vista" value={activeActor.participantId} onchange={(event) => participant = event.currentTarget.value}>{#each actors as actor (actor.participantId)}<option value={actor.participantId}>{name(actor.participantId)}</option>{/each}</select></label>{/if}
          {#key activeActor.participantId}<EnginePlayer {campaignId} {epoch} {run} view={preview} participantId={activeActor.participantId} {onUpdate} />{/key}
          {#if simulatedProgram?.content && !preview.reveals.some((reveal) => reveal.activationId === simulatedProgram.activationId)}<div class="ne-simulated-program"><p class="ne-kicker">In Diretta per {name(activeActor.participantId)}</p><DocumentReader {campaignId} content={simulatedProgram.content} /></div>{/if}
          {#each run.effects?.filter(e=>e.kind === 'gameAction' && e.recipients.includes(activeActor.participantId)) ?? [] as effect}
            {#each effect.allocations ?? [] as [recipient,reward]}{#if recipient===activeActor.participantId}<p class="ne-interaction-info"><Icon name="check" size={17} />{rewardLabel(reward)} · simulazione</p>{/if}{:else}<p class="ne-interaction-info">Ispirazione Eroica · simulazione</p>{/each}
          {/each}
        {:else if actors.length}
          <div class="ne-run-actors"><h4>Partecipanti</h4>
            <ul>{#each actors as actor (actor.participantId)}<li>
              <div><strong>{name(actor.participantId)}</strong><small>{statusLabels[actor.view.status]}</small></div>
              {#if actor.view.interaction?.response !== undefined && actor.view.interaction.response !== null}<p>{display(actor.view.interaction.response, actor.view.interaction.options)}</p>{/if}
              {#if actor.view.responses?.length}<details><summary>Risposte ({actor.view.responses.length})</summary><dl class="ne-monitor-responses">{#each actor.view.responses as receipt (receipt.activationId)}<div><dt>{receipt.title}</dt><dd>{display(receipt.correctedResponse ?? receipt.response, receipt.options)}</dd></div>{/each}</dl>
                {#each actor.correctableResponses ?? [] as correction (correction.activationId)}
                  {#if correction.correctionKind === 'prompt'}<RunIntervention {campaignId} participantName={name} {busy} onAction={act} history={{ ...correction, participantId: actor.participantId }} />
                  {:else if correction.rollId}<p class="ne-interaction-info">{correction.title} · Correzione disponibile nelle richieste di tiri fisici.</p>{/if}
                {/each}</details>{/if}
              {#if active && actor.view.status !== 'cancelled' && !run.recipients?.find((recipient) => recipient.participantId === actor.participantId)?.revoked}<button type="button" class="n-link" disabled={busy} onclick={() => act('revoke', { participantId: actor.participantId })}>Revoca accesso</button>{/if}
            </li>{/each}</ul>
          </div>
        {/if}
        {#if !simulation && run.effects?.some((effect) => effect.kind === 'gameAction')}<details class="n-tools ne-run-effects"><summary>Conseguenze applicate</summary><ul>{#each run.effects.filter((effect) => effect.kind === 'gameAction') as effect}{#each effect.allocations ?? [] as [recipient,reward]}<li>{rewardLabel(reward)} · {name(recipient)}</li>{:else}<li>Ispirazione Eroica · {effect.recipients.map(name).join(' · ')}</li>{/each}{/each}</ul></details>{/if}
        {#if failure}<p class="campaign-problem" role="alert">{failure}</p>{/if}
      </div>
    {/if}
  </section>
{/if}
