<script lang="ts">
  import { untrack } from 'svelte';
  import { latestRequest } from '../../campaigns/view';
  import { readRoster, restError, restWriter } from './api';
  import { declarationParticipants, restName, type Roster, type RestKind } from './model';
  let {campaignId, revision, onUpdate}: {campaignId:string; revision:number; onUpdate:()=>void} = $props();
  const requests = latestRequest();
  const writer = restWriter();
  let roster = $state.raw<Roster | null>(null);
  let kind = $state<RestKind>('short');
  let selected = $state<string[]>([]);
  let reasons = $state<Record<string,string>>({});
  let confirmed = $state(false);
  let sustained = $state<Record<string, boolean>>({});
  let newGameDay = $state<Record<string, boolean>>({});
  let restSongs = $state<Record<string, string>>({});
  let outsideReductions = $state<Record<string, boolean>>({});
  let tableReason = $state('');
  let busy = $state(false);
  let loading = $state(false);
  let problem = $state('');
  let receipt = $state('');
  const participants = $derived(declarationParticipants(roster?.participants ?? [], kind, selected, reasons, confirmed ? '' : tableReason));
  const songPerformers = $derived((roster?.participants ?? []).filter(row =>
    kind === 'short' && row.restSongDie && selected.includes(row.characterId)));
  async function load() {
    const request = requests.begin();
    loading = true;
    try {
      const result = await readRoster(campaignId, request.signal);
      if (request.current()) roster = result;
    } catch (error) {
      if (request.current()) { roster = null; problem = restError(error); }
    } finally { if (request.current()) loading = false; }
  }
  $effect(() => {
    void revision; void campaignId;
    untrack(() => void load());
    return requests.cancel;
  });
  async function declare() {
    if (!roster || !participants || busy || loading || (!confirmed && !tableReason.trim())) return;
    busy = true;
    problem = ''; receipt = '';
    try {
      const needsRecoveryCheck = new Set(roster.participants.filter(p =>
        p.needsExhaustionRecoveryConfirmation && !p.exhaustionRecoveryBlocked).map(p => p.characterId));
      const dailyRecovery = new Set(roster.participants.filter(p => p.dailySlotRecoveryUsed).map(p => p.characterId));
      const performers = new Set(songPerformers.map(p => p.characterId));
      const beneficiaries = new Set(roster.participants.filter(p => p.restSongBeneficiary).map(p => p.characterId));
      const members = participants.map(selection => {
        const id = selection.characterId;
        const reductions = kind === 'long' ? roster?.participants.find(row => row.characterId === id)
          ?.reductionConfirmations?.filter(row => outsideReductions[row.effectId]).map(row => row.effectId) : undefined;
        return {
          ...selection,
          exhaustionRecoveryConfirmed: kind === 'long' && sustained[id] && needsRecoveryCheck.has(id) || undefined,
          newGameDay: newGameDay[id] && dailyRecovery.has(id) || undefined,
          restSongPerformerId: performers.has(restSongs[id]) && beneficiaries.has(id) ? restSongs[id] : undefined,
          confirmedReductions: reductions?.length ? reductions : undefined,
        };
      });
      const result = await writer.declare(campaignId, roster, kind, members, confirmed);
      const n = result.participants.length;
      receipt = restName[kind] + ' dichiarato per ' + n + (n === 1 ? ' personaggio.' : ' personaggi.');
      selected = []; reasons = {}; confirmed = false; sustained = {}; newGameDay = {}; restSongs = {}; outsideReductions = {}; tableReason = '';
      onUpdate();
    } catch (error) { problem = restError(error); await load(); }
    finally { busy = false; }
  }
</script>

<section class="campaign-panel campaign-stack" aria-label="Dichiara un riposo" data-pwa-update-blocked={busy ? '' : undefined}>
  <h3>Dichiara un riposo</h3>
  {#if roster}
    <form class="campaign-stack" aria-busy={busy} onsubmit={event => {event.preventDefault(); void declare();}}>
      <fieldset disabled={busy}>
        <legend>Tipo di riposo</legend>
        <div class="campaign-actions">
          {#each ['short','long'] as option}
            <label><input type="radio" name="rest-kind" value={option} bind:group={kind}
              onchange={() => {confirmed = false; reasons = {}; sustained = {}; tableReason = '';}} />{restName[option as RestKind]}</label>
          {/each}
        </div>
      </fieldset>
      <fieldset disabled={busy}>
        <legend>Personaggi</legend>
        {#if roster.participants.length}
          <div class="campaign-actions">
            <button type="button" onclick={() => selected = roster!.participants.filter(p => p[kind].every(rule => rule.canOverride)).map(p => p.characterId)}>Seleziona tutti</button>
            {#if selected.length}<button type="button" onclick={() => selected = []}>Deseleziona tutti</button>{/if}
          </div>
          {#each roster.participants as p (p.characterId)}
            <div class="participant">
              <label><input type="checkbox" value={p.characterId} bind:group={selected}
                disabled={p[kind].some(rule => !rule.canOverride) && !selected.includes(p.characterId)} />{p.name}</label>
              {#each p[kind] as rule}<p class="campaign-muted">{rule.message}</p>{/each}
              {#if kind === 'long' && selected.includes(p.characterId)}
                {#if p.exhaustionRecoveryBlocked}
                  <p class="campaign-muted">Prima di recuperare Esaurimento, verifica le cause nel pannello Effetti.</p>
                {:else if p.needsExhaustionRecoveryConfirmation}
                  <label><input type="checkbox" bind:checked={sustained[p.characterId]} />
                    Ha mangiato e bevuto · riduci l’Esaurimento 2014</label>
                {/if}
                {#each p.reductionConfirmations ?? [] as reduction (reduction.effectId)}
                  <label><input type="checkbox" bind:checked={outsideReductions[reduction.effectId]} />
                    Ha riposato fuori dall’area di {reduction.name}</label>
                {/each}
              {/if}
              {#if selected.includes(p.characterId) && p.dailySlotRecoveryUsed}
                <label><input type="checkbox" bind:checked={newGameDay[p.characterId]} />
                  È iniziato un nuovo giorno di gioco dall’ultimo recupero giornaliero degli slot</label>
              {/if}
              {#if p.restSongBeneficiary && selected.includes(p.characterId) && songPerformers.length}
                <label>Canto del Riposo udito da {p.name}
                  <select bind:value={restSongs[p.characterId]}>
                    <option value="">Nessun canto applicabile</option>
                    {#each songPerformers as performer (performer.characterId)}
                      <option value={performer.characterId}>{performer.name} · d{performer.restSongDie}</option>
                    {/each}
                  </select>
                </label>
              {/if}
              {#if selected.includes(p.characterId) && p[kind].length && p[kind].every(rule => rule.canOverride) && (confirmed || !tableReason.trim())}
                <label class="reason">Motivo della deroga per {p.name}<input type="text" maxlength="500" required bind:value={reasons[p.characterId]} /></label>
              {/if}
            </div>
          {/each}
        {:else}<p>Nessun personaggio attivo disponibile.</p>{/if}
        {#if songPerformers.length && roster.participants.some(p => p.restSongBeneficiary && selected.includes(p.characterId))}
          <p>Assegna il canto effettivamente eseguito a chi può udirlo e ne soddisfa i requisiti al tavolo.</p>
        {/if}
      </fieldset>
      {#if roster.attestations[kind].length}
        <ul>{#each roster.attestations[kind] as text}<li>{text}</li>{/each}</ul>
      {/if}
      <label><input type="checkbox" disabled={busy} bind:checked={confirmed} />Confermo i requisiti del riposo</label>
      {#if !confirmed}
        <label class="reason">Motivo della deroga ai requisiti del tavolo
          <input type="text" maxlength="500" disabled={busy} bind:value={tableReason} />
        </label>
      {/if}
      <div class="campaign-actions"><button class="campaign-primary" disabled={busy || loading || !participants || (!confirmed && !tableReason.trim())}>Dichiara riposo</button></div>
    </form>
  {:else if loading}<p role="status">Caricamento dei partecipanti…</p>
  {:else}<button type="button" onclick={load}>Ricarica partecipanti</button>{/if}
  {#if problem}<p class="campaign-problem" role="alert">{problem}</p>{/if}
  {#if receipt}<p role="status">{receipt}</p>{/if}
</section>
<style>
  fieldset {border:0; margin:0; padding:0; min-width:0}
  legend {font-weight:var(--weight-medium); margin-block-end:var(--space-2)}
  label {display:inline-flex; gap:var(--space-2); align-items:center; min-height:var(--control-min)}
  input[type='checkbox'],input[type='radio'] {accent-color:var(--accent); width:1.15rem; height:1.15rem}
  .participant {padding-block:var(--space-1); border-bottom:1px solid var(--border)}
  .participant p {margin:0 0 var(--space-2)}
  .reason {display:grid; justify-items:start; margin-bottom:var(--space-2)}
</style>
