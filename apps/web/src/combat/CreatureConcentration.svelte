<script lang="ts">
  import { readEntry, searchCatalog, type CatalogDetail, type CatalogItem } from '../catalog/api';
  import CompanionDialog from '../game/runtime/CompanionDialog.svelte';
  import { combatError } from './api';
  import type { CombatParticipant } from './model';
  import type { CombatSession } from './session.svelte';

  let { campaignId, participant, participants = [], session, isDm = false }: {
    campaignId: string; participant: CombatParticipant; participants?: CombatParticipant[]; session: CombatSession; isDm?: boolean;
  } = $props();
  type Action = 'spell' | 'class' | 'targets' | 'environment' | 'end';
  const titles: Record<Action, string> = {
    spell: 'Dichiara concentrazione', class: 'Progressione della creatura', targets: 'Applica effetti dipendenti',
    environment: 'Richiedi un tiro ambientale', end: 'Termina concentrazione',
  };
  let action = $state<Action>();
  let query = $state('');
  let entries = $state.raw<CatalogItem[]>([]);
  let detail = $state.raw<CatalogDetail>();
  let chosen = $state.raw<CatalogItem>();
  let level = $state<number>();
  let difficulty = $state<number>(10);
  let targets = $state<string[]>([]);
  let confirmReplacement = $state(false);
  let loading = $state(false);
  let error = $state('');
  let expectedRevision = $state<number>();

  const focus = $derived(participant.concentration);
  const revision = $derived(isDm ? session.view?.active?.revision : participant.economy?.revision);
  const busy = $derived(session.busy || session.uncertain);
  const baseRank = $derived(typeof detail?.data.level === 'number' ? detail.data.level : undefined);
  const ranks = $derived.by(() => {
    const data = detail?.data;
    if (baseRank === undefined || !data) return [];
    const steps = Array.isArray(data.castDurationSteps) ? data.castDurationSteps : [];
    return Array.from({ length: 10 - baseRank }, (_, i) => baseRank + i).filter(rank =>
      (steps.filter(step => typeof step.at === 'number' && step.at <= rank).at(-1) ?? data).concentration === true);
  });
  const levels = $derived(Array.isArray(detail?.data.levels)
    ? detail.data.levels.map(item => item.level).filter((value): value is number => Number.isInteger(value)) : []);

  $effect(() => {
    const kind = action;
    const text = query.trim();
    if ((kind !== 'spell' && kind !== 'class') || chosen) return;
    if (!text) {
      entries = [];
      error = '';
      loading = false;
      return;
    }
    const controller = new AbortController();
    loading = true;
    error = '';
    entries = [];
    const timer = setTimeout(async () => {
      try {
        const result = await searchCatalog(campaignId, { q:text, kind, source:'', offset:0 }, 'it', controller.signal);
        if (!controller.signal.aborted) entries = result.items;
      } catch (reason) {
        if (!controller.signal.aborted) error = combatError(reason, 'Impossibile leggere il Compendium.');
      } finally {
        if (!controller.signal.aborted) loading = false;
      }
    }, 140);
    return () => { clearTimeout(timer); controller.abort(); };
  });

  $effect(() => {
    const item = chosen;
    if (!item) return;
    const controller = new AbortController();
    loading = true;
    error = '';
    void readEntry(campaignId, { entryId:item.id, releaseId:item.releaseId, revision:item.revision }, 'it', controller.signal)
      .then(result => { if (!controller.signal.aborted) detail = result; })
      .catch(reason => { if (!controller.signal.aborted) error = combatError(reason, 'Fonte non disponibile.'); })
      .finally(() => { if (!controller.signal.aborted) loading = false; });
    return () => controller.abort();
  });

  function open(next: Action) {
    query = '';
    chosen = undefined;
    detail = undefined;
    level = undefined;
    difficulty = 10;
    entries = [];
    error = '';
    targets = [];
    loading = false;
    confirmReplacement = false;
    expectedRevision = revision;
    action = next;
  }
  function pick(item: CatalogItem | undefined) {
    chosen = item;
    detail = undefined;
    level = undefined;
  }
  async function submit(event: SubmitEvent) {
    event.preventDefault();
    const participantId = participant.id;
    const concentrationId = focus?.id;
    let command: string;
    let payload: object;
    switch (action) {
      case 'spell':
        if (!detail || level === undefined || !ranks.includes(level)) return;
        command = 'startCreatureConcentration';
        payload = { participantId, expectedConcentrationId:concentrationId ?? null, confirmReplacement, castLevel:level,
          spell:{ entryId:detail.id, packId:detail.packId, packVersion:detail.version, revision:detail.revision } };
        break;
      case 'class':
        if (!detail || level === undefined || !levels.includes(level)) return;
        command = 'setCreatureProgression';
        payload = { participantId, progression:{ level, source:{ entryId:detail.id, releaseId:detail.releaseId, revision:detail.revision } } };
        break;
      case 'targets':
        command = 'applyCreatureConcentration';
        payload = { participantId, concentrationId, targetParticipantIds:[...targets] };
        break;
      case 'environment':
        command = 'requestCreatureConcentrationCheck';
        payload = { participantId, concentrationId, dc:difficulty };
        break;
      case 'end':
        command = 'endCreatureConcentration';
        payload = { participantId, concentrationId };
        break;
      default: return;
    }
    if (await session.command(command, payload, expectedRevision)) action = undefined;
  }
</script>

<section class="cb-stat-section" aria-label="Concentrazione della creatura">
  {#if focus}
    <p><strong>Concentrazione</strong> · {focus.name}
      {#if focus.durationStatus === 'suspended'} · Attivo{:else if focus.roundsRemaining !== null} · {focus.roundsRemaining} round{/if}
    </p>
    {#if focus.lair}
      <p>Sensore · {focus.lair.sensor.location} · {focus.lair.sensor.sense === 'seeing' ? 'Vista' : 'Udito'}</p>
      {#if isDm && participant.economy?.pools.some(pool => pool.id === 'bonusAction' && pool.available)}
        <button type="button" class="shell-button" disabled={busy}
          onclick={() => session.command('creatureAction', {participantId:participant.id, operation:'setLairConcentrationSense',
            concentrationId:focus.id, sense:focus.lair?.sensor.sense === 'seeing' ? 'hearing' : 'seeing'}, revision)}>
          {focus.lair.sensor.sense === 'seeing' ? 'Passa all’udito' : 'Passa alla vista'} · Azione bonus
        </button>
      {/if}
    {/if}
  {/if}
  <div class="cb-actions">
    {#if !participant.dead && participant.hp !== 0}
      <button type="button" class="shell-button" disabled={busy} onclick={() => open('spell')}>{focus ? 'Sostituisci concentrazione' : titles.spell}</button>
    {/if}
    {#if focus}
      <button type="button" class="shell-button" disabled={busy} onclick={() => open('end')}>Termina</button>
      {#if isDm}
        {#if focus.durationStatus === 'suspended'}
          <button type="button" class="shell-button" disabled={busy}
            onclick={() => session.command('resumeCreatureConcentration', { participantId:participant.id, concentrationId:focus?.id }, revision)}>Riprendi conteggio</button>
        {/if}
        {#if focus.canApplyEffects !== false}
          <button type="button" class="shell-button" disabled={busy} onclick={() => open('targets')}>{titles.targets}</button>
        {/if}
        <button type="button" class="shell-button" disabled={busy} onclick={() => open('environment')}>Tiro ambientale</button>
      {/if}
    {/if}
    {#if isDm && !participant.sidekick}
      <button type="button" class="shell-button" disabled={busy} onclick={() => open('class')}>
        {participant.creatureProgression ? 'Progressione · Livello ' + participant.creatureProgression.level : 'Configura progressione'}
      </button>
    {/if}
  </div>
</section>

{#if action}
  <CompanionDialog title={titles[action]} onclose={() => action = undefined}>
    <form class="cb-form" onsubmit={submit}>
      {#if action === 'spell' || action === 'class'}
        {#if action === 'spell'}<p class="shell-hint">Registra un incantesimo già risolto al tavolo.</p>{/if}
        {#if chosen}
          <p>{chosen.name} · {chosen.sourceName}</p>
          <button type="button" class="shell-button" onclick={() => pick(undefined)}>Cambia fonte</button>
        {:else}
          <label class="shell-field">{action === 'spell' ? 'Nome dell’incantesimo' : 'Nome della classe'}
            <input type="search" bind:value={query} />
          </label>
          {#each entries as entry (`${entry.id}:${entry.releaseId}:${entry.revision}`)}
            <button type="button" class="shell-button" onclick={() => pick(entry)}>{entry.name} · {entry.sourceName}</button>
          {/each}
        {/if}
        {#if loading}<p class="shell-hint" role="status">Lettura del Compendium…</p>{/if}
        {#if error}<p class="shell-alert" role="alert">{error}</p>{/if}
        {#if detail}
          {@const choices = action === 'spell' ? ranks : levels}
          {#if choices.length}
            <label class="shell-field">{action === 'spell' ? 'Grado del lancio' : 'Livello acquisito'}
              <select required bind:value={level}>
                <option value={undefined} disabled>Scegli</option>
                {#each choices as value (value)}<option {value}>{value}</option>{/each}
              </select>
            </label>
          {:else}<p class="shell-hint">{action === 'spell' ? 'La fonte non richiede concentrazione.' : 'La fonte non definisce livelli.'}</p>{/if}
        {/if}
        {#if action === 'spell' && focus}
          <label class="cb-check"><input type="checkbox" bind:checked={confirmReplacement} required /> Termina la concentrazione su {focus.name}</label>
        {/if}
      {:else if action === 'targets'}
        <fieldset class="cb-check-list"><legend>Destinatari</legend>
          {#each participants.filter(row => !row.dead) as row (row.id)}
            <label class="cb-check"><input type="checkbox" value={row.id} bind:group={targets} /> {row.name}</label>
          {/each}
        </fieldset>
      {:else if action === 'environment'}
        <label class="shell-field">CD <input type="number" min="1" required bind:value={difficulty} /></label>
      {:else}
        <p>Terminare la concentrazione di {participant.name} su {focus?.name}?</p>
      {/if}
      <button type="submit" class="shell-button shell-primary" disabled={busy || revision !== expectedRevision
        || ((action === 'spell' || action === 'class') && level === undefined)
        || (action === 'spell' && !!focus && !confirmReplacement) || (action === 'targets' && !targets.length)}>Conferma</button>
    </form>
  </CompanionDialog>
{/if}
