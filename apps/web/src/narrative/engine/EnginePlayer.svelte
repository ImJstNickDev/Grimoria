<script lang="ts">
  import { renderBackstory } from '../../builder/profile-markdown';
  import Icon from '../../ui/Icon.svelte';
  import KeyRound from '@lucide/svelte/icons/key-round';
  import BlockIcon from './BlockIcon.svelte';
  import RevealDisplay from './RevealDisplay.svelte';
  import RevealArt from './RevealArt.svelte';
  import { commandWriter } from '../api';
  import { getNarrativeDrafts } from '../drafts';
  import { engineMessage, statusLabels, type PlayerState, type Run, type RunAction } from './engine-api';

  let { campaignId, epoch, run, view, participantId, onUpdate, onSuccess, standalone = false, historical = false }: {
    campaignId: string; epoch: string; run: Run; view: PlayerState; participantId?: string; onUpdate: () => void; onSuccess?: () => void; standalone?: boolean; historical?: boolean;
  } = $props();
  const write = commandWriter();
  const drafts = getNarrativeDrafts().engineAnswers;
  const uid = $props.id();
  let previousActivation = '', previousResponse = '';
  let busy = $state(false), failure = $state(''), answer = $state<unknown>(), sent = $state(false), clock = $state(Date.now());
  let inProgress = $derived(view.status === 'running');
  let interaction = $derived(view.interaction);
  let reveal = $derived(interaction?.type === 'reveal');
  let roll = $derived(interaction?.type === 'roll');
  let prompt = $derived(interaction?.type === 'prompt');
  const canInteract = $derived(inProgress && (interaction?.canRespond ?? true));
  const responded = $derived(!!interaction?.responseStatus || (interaction?.response !== undefined && interaction.response !== null));
  const responseLabel = $derived(interaction?.responseStatus === 'abstained' ? 'Astensione' : interaction?.responseStatus === 'declined' ? 'Rifiuto' : label(interaction?.response));
  let options = $derived(interaction?.options ?? []);
  const duration = $derived(Math.max(0, Math.ceil(((interaction?.deadlineAtMs ?? 0) - clock) / 1000)));
  const time = $derived(duration >= 3600 ? `${Math.floor(duration / 3600)} h ${Math.floor(duration % 3600 / 60)} min` : duration >= 60 ? `${Math.floor(duration / 60)}:${String(duration % 60).padStart(2, '0')}` : `${duration} s`);
  const selected = $derived(Array.isArray(answer) ? answer as string[] : []);
  const minimum = $derived(interaction?.minSelections ?? 1);
  const maximum = $derived(interaction?.maxSelections ?? options.length);
  const bounded = $derived(interaction?.kind === 'multiple' && (interaction.minSelections != null || interaction.maxSelections != null));
  const canAnswer = $derived(interaction?.kind === 'confirm' || (roll || interaction?.kind === 'number' ? typeof answer === 'number' : interaction?.kind === 'multiple' ? selected.length >= minimum && selected.length <= maximum : typeof answer === 'string' && answer.trim().length > 0));
  $effect(() => {
    const id = interaction?.activationId ?? '';
    const response = interaction?.response;
    const signature = JSON.stringify([response, interaction?.responseStatus]);
    if (id === previousActivation && signature === previousResponse) return;
    if (id !== previousActivation) failure = '';
    const key = draftKey(id);
    const buffered = drafts.get(key);
    if (buffered && buffered.signature !== signature) drafts.delete(key);
    previousActivation = id;
    previousResponse = signature;
    answer = buffered?.signature === signature ? buffered.value : response ?? undefined;
    sent = false;
  });
  $effect(() => {
    if (!interaction?.deadlineAtMs) return;
    clock = Date.now();
    const timer = setInterval(() => (clock = Date.now()), 1000);
    return () => clearInterval(timer);
  });
  function draftKey(activationId: string) {
    return [run.id, participantId ?? '', activationId].join('/');
  }
  function setAnswer(value: unknown) {
    answer = value;
    if (interaction?.activationId) drafts.set(draftKey(interaction.activationId), { value, signature: previousResponse });
  }
  async function act(action: RunAction['action'], value?: unknown) {
    if (!interaction || busy) return;
    const activationId = interaction.activationId;
    const key = draftKey(activationId);
    busy = true;
    failure = '';
    try {
      await write(campaignId, '/engine/runs/' + encodeURIComponent(run.id), 'PUT', epoch, {
        action, expectedRevision: run.revision, activationId,
        ...(run.simulation && participantId ? { participantId } : {}), ...(value === undefined ? {} : { value }),
      });
      sent = true;
      drafts.delete(key);
      onSuccess?.();
    } catch (error) {
      failure = engineMessage(error);
    } finally {
      busy = false;
      onUpdate();
    }
  }
  function label(value: unknown, available = options): string {
    if (Array.isArray(value)) return value.map((item) => label(item, available)).join(', ');
    if (value === true) return 'Confermata';
    return available.find((option) => option.id === value)?.label ?? String(value ?? '');
  }
  function choose(id: string) {
    if (interaction?.kind !== 'multiple') setAnswer(id);
    else setAnswer(selected.includes(id) ? selected.filter((item) => item !== id) : [...selected, id]);
  }
</script>

<section class="ne-player" class:ne-in-notice={standalone} aria-label={run.title} aria-busy={busy}>
  {#if !standalone && interaction}
    <header class="ne-player-kicker"><Icon name="radio" size={17} />{run.simulation ? 'Anteprima privata' : run.title}</header>
  {/if}
  {#if interaction}
    <article class="ne-interaction" class:ne-interaction-seal={reveal}>
      {#if reveal}<RevealArt animation={interaction.animation && interaction.animation !== 'none' ? interaction.animation : 'unfold'} />{/if}
      <header class="ne-interaction-header">
        {#if !reveal}<span class="ne-block-glyph" data-category="interaction"><BlockIcon op={interaction.type} size={22} /></span>{/if}
        <div><p class="ne-kicker">{reveal ? 'Segreto sigillato' : roll ? 'Tiro fisico' : interaction.kind === 'vote' ? 'Votazione' : 'Il Dungeon Master chiede'}</p><h2 id={uid}>{interaction.title}</h2></div>
        {#if interaction.deadlineAtMs}<span class="ne-clock" aria-label={inProgress ? 'Tempo restante ' + time : 'Scadenza sospesa'}><Icon name="activity" size={16} />{inProgress ? time : 'Scadenza sospesa'}</span>{/if}
      </header>
      {#if interaction.description}<div class="n-prose">{@html renderBackstory(interaction.description)}</div>{/if}
      {#if !inProgress}<p class="ne-interaction-info" role="status">{statusLabels[view.status]}.</p>{/if}
      {#if reveal}
        {#if interaction.mode === 'player'}<button type="button" class="n-primary" disabled={busy || sent || !canInteract} onclick={() => act('reveal')}><KeyRound size={17} aria-hidden="true" />Rivela il segreto</button>
        {:else}<p class="ne-interaction-info">Il sigillo si aprirà quando lo decide il Dungeon Master.</p>{/if}
      {:else if prompt || (roll && run.simulation)}
        {#if responded && !canInteract}
          <p class="ne-interaction-info"><Icon name="check" size={17} />Risposta registrata <strong>{responseLabel}</strong></p>
        {:else}
          <form onsubmit={(event) => { event.preventDefault(); if (canAnswer && canInteract && !busy) void act(roll ? 'rollResult' : 'respond', interaction?.kind === 'confirm' ? true : answer); }}>
            <fieldset disabled={busy || !canInteract}>
              {#if options.length}
                <div class="ne-choice-options">
                  {#if bounded}<p class="ne-choice-bounds">{minimum === maximum ? `Scegli ${minimum} ${minimum === 1 ? 'opzione' : 'opzioni'}` : `Scegli da ${minimum} a ${maximum} opzioni`} · {selected.length} {selected.length === 1 ? 'selezionata' : 'selezionate'}</p>{/if}
                  {#each options as option, index (option.id)}
                    {@const checked = interaction.kind === 'multiple' ? selected.includes(option.id) : answer === option.id}
                    <label class="ne-choice" class:ne-choice-selected={checked} class:ne-choice-unavailable={interaction.kind === 'multiple' && !checked && selected.length >= maximum}>
                      <input type={interaction.kind === 'multiple' ? 'checkbox' : 'radio'} name={uid} {checked} disabled={interaction.kind === 'multiple' && !checked && selected.length >= maximum} onchange={() => choose(option.id)} />
                      <span class="ne-choice-key">{String.fromCharCode(65 + index)}</span><strong>{option.label}</strong>
                    </label>
                  {/each}
                </div>
              {:else if roll || interaction.kind === 'number'}
                <label>{roll ? 'Totale del tiro di prova' : 'Numero'}<input type="number" inputmode={roll ? 'numeric' : 'decimal'} step={roll ? '1' : 'any'} value={typeof answer === 'number' ? answer : ''} oninput={(event) => { const number = event.currentTarget.valueAsNumber; setAnswer(Number.isFinite(number) ? number : undefined); }} /></label>
              {:else if interaction.kind === 'text'}
                <label>Risposta<textarea rows="3" maxlength="4000" value={typeof answer === 'string' ? answer : ''} oninput={(event) => setAnswer(event.currentTarget.value)}></textarea></label>
              {/if}
              {#if prompt && (interaction.allowAbstain || interaction.allowDecline)}<div class="ne-answer-alternatives">
                {#if interaction.allowAbstain}<button type="button" class="n-link" onclick={() => act('abstain')}>Astieniti</button>{/if}
                {#if interaction.allowDecline}<button type="button" class="n-link" onclick={() => act('decline')}>Rifiuta</button>{/if}
              </div>{/if}
              <div class="ne-answer-footer">
                {#if prompt}<span><Icon name={interaction.visibility === 'individual' ? 'eye' : 'eye-off'} size={16} />{interaction.visibility === 'individual' ? 'Visibile al pubblico' : interaction.visibility === 'aggregate' ? 'Esito condiviso in forma aggregata' : 'Risposta privata'}</span>{/if}
                <button type="submit" class="n-primary" disabled={!canAnswer || (sent && !interaction.editable)}>{roll ? 'Registra il tiro di prova' : interaction.kind === 'confirm' ? 'Conferma' : responded ? 'Aggiorna risposta' : 'Invia risposta'}</button>
              </div>
            </fieldset>
          </form>
        {/if}
        {#if interaction.resolutionReason}<p class="ne-interaction-info">Il Dungeon Master deve confermare l’esito.</p>{/if}
        {#if interaction.aggregate && Object.keys(interaction.aggregate).length}
          <dl class="ne-vote-results">{#each Object.entries(interaction.aggregate) as [id, count]}<div><dt>{label(id)}</dt><dd>{count}</dd></div>{/each}</dl>
        {/if}
        {#if interaction.responses && Object.keys(interaction.responses).length}
          <ul class="ne-vote-public" aria-label="Voti pubblici">{#each Object.values(interaction.responses) as value}<li>{label(value)}</li>{/each}</ul>
        {/if}
      {:else if roll && !standalone}
        <p class="ne-interaction-info">{interaction.awaitingConfirmation ? 'Totale registrato. Il Dungeon Master deve confermare l’esito.' : 'Registra il risultato nei tiri fisici in Diretta.'}</p>
      {/if}
      {#if failure}<p class="campaign-problem" role="alert">{failure}</p>{/if}
      {#if (sent || responded) && interaction.editable}<p role="status" class="ne-interaction-info">{responded ? 'Risposta registrata' + (responseLabel ? ' · ' + responseLabel : '') : 'Risposta inviata'}.</p>{/if}
    </article>
  {:else if run.simulation && view.status === 'running'}
    <p class="ne-interaction-info" role="status">La simulazione è in attesa del prossimo passaggio.</p>
  {:else if run.simulation}<p class="ne-interaction-info" role="status">{statusLabels[view.status]}.</p>{/if}
  {#each (view.reveals ?? []).slice().reverse() as item (item.activationId)}
    <RevealDisplay {campaignId} reveal={item} scope={[campaignId, epoch, run.id, participantId ?? ''].join('/')} preview={run.simulation && participantId ? run.effects?.find((effect) => effect.activationId === item.activationId && effect.recipients.includes(participantId) && effect.kind === 'publish')?.content : undefined} {standalone} {historical} simulation={!!run.simulation} />
  {/each}
  {#if view.responses?.length}
    <details class="n-tools ne-response-history"><summary>Risposte registrate ({view.responses.length})</summary>
      <dl>{#each view.responses as item (item.activationId)}<div><dt>{item.title}</dt><dd>{item.status === 'abstained' ? 'Astensione' : item.status === 'declined' ? 'Rifiuto' : label(item.correctedResponse ?? item.response, item.options)}{#if item.aggregate && Object.keys(item.aggregate).length}<ul class="ne-receipt-votes">{#each Object.entries(item.aggregate) as [id, count]}<li>{label(id, item.options)} · {count}</li>{/each}</ul>{/if}{#if item.responses && Object.keys(item.responses).length}<ul class="ne-receipt-votes">{#each Object.values(item.responses) as value}<li>{label(value, item.options)}</li>{/each}</ul>{/if}</dd></div>{/each}</dl>
    </details>
  {/if}
</section>
