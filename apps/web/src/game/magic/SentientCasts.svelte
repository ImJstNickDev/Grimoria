<script lang="ts">
  import { campaignPath } from '../../campaigns/api';
  import { api, errorMessage } from '../../ui/api';

  type Trigger = 'turnStart' | 'afterWielderCast' | 'whileControllingWielder';
  type EndCause = 'instructionCompleted' | 'damageByCasterOrAlly' | 'concentrationLost' | 'dispelled';
  type Turn = { encounterId: string; participantId: string; actionRevision: number };
  type Cast = {
    id: string; castRevision: number; spellName: string; caster: {id: string; name: string}; saveDc: number | null;
    saveAbility: string | null; state: 'scheduled' | 'pendingSave' | 'active' | 'ended' | 'cancelled';
    rollId?: string | null; recordedTotal?: number | null;
    endEvents?: EndCause[];
    dismissScheduled?: boolean; endsAtTurnEnd?: boolean; concentration: boolean;
    duration: {amount?: number; unit?: string};
    outcome?: {physicalTotal: number; succeeded: boolean; instruction: string};
  };
  type Item = {
    itemId: string; itemRevision: number; name: string; attuned: boolean; dawnOccurrence: number | null;
    control?: {checkSucceeded: boolean} | null; controlDc: number | null;
    abilities: {index: number; spellName: string; trigger: Trigger; available: boolean; oncePerDawn: boolean}[];
  };
  type Projection = {
    casts: Cast[]; items: Item[]; revision: number; membershipEpoch: string;
    sessionId: string | null; expectedTurn: Turn | null; currentWielderTurn: boolean;
  };
  type Operation =
    | {kind: 'cast'; itemId: string; expectedItemRevision: number; ability: number}
    | {kind: 'control'; itemId: string; expectedItemRevision: number; physicalTotal: number; expectedTurn: Turn | null}
    | {kind: 'dawn'; itemId: string; expectedItemRevision: number; occurrence: number}
    | {kind: 'resolve'; castId: string; castRevision: number; physicalTotal?: number; instruction: string}
    | {kind: 'requestSave'; castId: string; castRevision: number}
    | {kind: 'end'; castId: string; castRevision: number; expectedTurn: Turn | null; cause?: EndCause};

  let {campaignId, characterId, revision, isDm, onUpdate}: {
    campaignId: string; characterId: string; revision: number; isDm: boolean; onUpdate: () => void;
  } = $props();
  const path = $derived(`${campaignPath(campaignId)}/characters/${encodeURIComponent(characterId)}/magic/sentient`);
  let loaded = $state.raw<{path: string; data: Projection} | null>(null);
  const projection = $derived(loaded?.path === path ? loaded.data : null);
  let refresh = $state(0);
  let pending = $state<{cast: Cast; kind?: 'finish'} | {item: Item; kind: 'control' | 'dawn'} | null>(null);
  let physicalTotal = $state<number | undefined>();
  let instruction = $state('');
  let endCause = $state<EndCause | ''>('');
  let busy = $state(false);
  let error = $state('');
  let expanded = $state(false);
  const seenPending = new Set<string>();
  let prepared: {fingerprint: string; commandId: string} | undefined;
  const states = {
    scheduled: 'Al prossimo inizio turno', pendingSave: 'Tiro salvezza da registrare',
    active: 'Attivo', ended: 'Terminato', cancelled: 'Annullato',
  } as const;
  const abilities: Record<string, string> = {str: 'Forza', dex: 'Destrezza', con: 'Costituzione', int: 'Intelligenza', wis: 'Saggezza', cha: 'Carisma'};
  const units: Record<string, string> = {round: 'round', minute: 'min', hour: 'ore', day: 'giorni'};
  const causes: Record<EndCause, string> = {
    instructionCompleted: 'Istruzione completata', damageByCasterOrAlly: 'Danno dal lanciatore o da un suo alleato',
    concentrationLost: 'Concentrazione terminata', dispelled: 'Effetto dissolto',
  };

  $effect(() => {
    const current = path;
    void revision;
    void refresh;
    const controller = new AbortController();
    void api<Projection>(current, {signal: controller.signal}).then(data => {
      if (!controller.signal.aborted) loaded = {path: current, data};
    }).catch(cause => {
      if (!controller.signal.aborted && isDm) error = errorMessage(cause, 'Lanci degli oggetti non disponibili.');
    });
    return () => controller.abort();
  });

  $effect(() => {
    for (const cast of projection?.casts ?? []) {
      if (cast.state === 'pendingSave' && !seenPending.has(cast.id)) {
        seenPending.add(cast.id);
        expanded = true;
      }
    }
  });

  function open(selection: NonNullable<typeof pending>) {
    pending = selection;
    physicalTotal = undefined;
    instruction = '';
    endCause = '';
    error = '';
  }

  async function send(operation: Operation) {
    if (!projection || busy) return;
    const request = {
      protocolVersion: 1, expectedRevision: projection.revision, expectedMembershipEpoch: projection.membershipEpoch,
      expectedSessionId: projection.sessionId, operation,
    };
    const fingerprint = JSON.stringify([path, request]);
    if (prepared?.fingerprint !== fingerprint) prepared = {fingerprint, commandId: crypto.randomUUID()};
    busy = true;
    error = '';
    try {
      await api(path, {method: 'POST', body: {...request, commandId: prepared.commandId}});
      prepared = undefined;
      pending = null;
      onUpdate();
    } catch (cause) {
      error = errorMessage(cause, 'Operazione non riuscita.');
    } finally {
      refresh += 1;
      busy = false;
    }
  }

  function submit() {
    if (!pending) return;
    if ('cast' in pending) {
      const {id, castRevision, rollId} = pending.cast;
      if (pending.kind === 'finish') {
        if (endCause) void send({kind: 'end', castId: id, castRevision, expectedTurn: null, cause: endCause});
        return;
      }
      if (rollId || physicalTotal !== undefined) void send({kind: 'resolve', castId: id, castRevision,
        ...(rollId ? {} : {physicalTotal}), instruction: instruction.trim()});
    } else {
      const {itemId, itemRevision, dawnOccurrence} = pending.item;
      const expectedItemRevision = itemRevision;
      if (pending.kind === 'control' && physicalTotal !== undefined) {
        void send({kind: 'control', itemId, expectedItemRevision, physicalTotal, expectedTurn: projection?.expectedTurn ?? null});
      } else if (pending.kind === 'dawn') {
        void send({kind: 'dawn', itemId, expectedItemRevision, occurrence: (dawnOccurrence ?? 0) + 1});
      }
    }
  }
</script>

{#if (projection?.casts.length || projection?.items.length) || error}
  <details class="sentient-casts" open={expanded} ontoggle={event => expanded = event.currentTarget.open}>
    <summary>Lanci degli oggetti</summary>
    {#if error}<p class="campaign-problem" role="alert">{error}</p>{/if}
    {#each projection?.items ?? [] as item (item.itemId)}
      <section class="row">
        <strong>{item.name}</strong>
        <div class="actions">
          {#each item.abilities as ability (ability.index)}
            {#if ability.trigger !== 'afterWielderCast'}
              <button type="button" class="shell-button" disabled={busy || !ability.available || (ability.trigger === 'turnStart' && !projection?.expectedTurn)}
                onclick={() => send({kind: 'cast', itemId: item.itemId, expectedItemRevision: item.itemRevision, ability: ability.index})}>
                {ability.trigger === 'turnStart' ? 'Programma' : 'Lancia'} {ability.spellName}
              </button>
            {/if}
          {/each}
          {#if item.controlDc && item.attuned && !item.control}
            <button type="button" class="shell-button" disabled={busy} onclick={() => open({item, kind: 'control'})}>Registra il tiro di controllo</button>
          {:else if item.control}
            <span>{item.control.checkSucceeded ? 'Il portatore controlla l’oggetto' : 'L’oggetto controlla il portatore'}</span>
          {/if}
          {#if item.abilities.some(ability => ability.oncePerDawn)}
            <button type="button" class="shell-button" disabled={busy} onclick={() => open({item, kind: 'dawn'})}>Registra la nuova alba</button>
          {/if}
        </div>
      </section>
    {/each}
    {#each (projection?.casts ?? []).filter(cast => cast.state !== 'cancelled') as cast (cast.id)}
      <section class="row">
        <strong>{cast.spellName} · {cast.caster.name}</strong>
        <span class="facts">{states[cast.state]}{#if cast.saveDc} · CD {cast.saveDc}{/if}{#if cast.duration.amount && cast.duration.unit} · {cast.duration.amount} {units[cast.duration.unit] ?? cast.duration.unit}{/if}{#if cast.concentration} · Concentrazione dell’oggetto{/if}</span>
        {#if cast.outcome && !cast.outcome.succeeded}<p>{cast.outcome.instruction}</p>{/if}
        {#if isDm}
          <div class="actions">
            {#if cast.state === 'pendingSave'}
              {#if cast.saveAbility && !cast.rollId}
                <button type="button" class="shell-button" disabled={busy}
                  onclick={() => send({kind: 'requestSave', castId: cast.id, castRevision: cast.castRevision})}>Richiedi tiro fisico</button>
              {/if}
              {#if cast.rollId && cast.recordedTotal == null}<span>In attesa del tiro fisico</span>{/if}
              <button type="button" class="shell-button" disabled={busy || Boolean(cast.rollId && cast.recordedTotal == null)}
                onclick={() => open({cast})}>{cast.rollId ? 'Conferma esito' : 'Registra il tiro salvezza'}</button>
            {/if}
            {#if cast.state === 'scheduled' || (cast.state === 'active' && cast.endsAtTurnEnd)}
              <button type="button" class="shell-button" disabled={busy || cast.dismissScheduled || (cast.state === 'active' && cast.endsAtTurnEnd && !projection?.currentWielderTurn)}
                onclick={() => send({kind: 'end', castId: cast.id, castRevision: cast.castRevision, expectedTurn: projection?.expectedTurn ?? null})}>
                {cast.state === 'scheduled' ? 'Annulla' : 'Termina a fine turno'}
              </button>
            {/if}
            {#if cast.state === 'active'}
              <button type="button" class="shell-button" disabled={busy}
                onclick={() => open({cast, kind: 'finish'})}>Registra la fine dell’effetto</button>
            {/if}
          </div>
        {/if}
      </section>
    {/each}
    {#if isDm && pending}
      <form class="row" onsubmit={event => {event.preventDefault(); submit();}}>
        {#if 'cast' in pending && pending.kind === 'finish'}
          <label>Causa della fine
            <select bind:value={endCause} required>
              <option value="">Scegli una causa</option>
              {#each pending.cast.endEvents ?? [] as cause (cause)}<option value={cause}>{causes[cause]}</option>{/each}
            </select>
          </label>
        {:else if 'cast' in pending}
          {#if pending.cast.rollId}
            <p>Totale fisico {pending.cast.recordedTotal} contro CD {pending.cast.saveDc}</p>
          {:else}
            <label>Totale fisico{pending.cast.saveAbility ? ` · ${abilities[pending.cast.saveAbility]}` : ''} contro CD {pending.cast.saveDc}
              <input type="number" min="-1000" max="1000" step="1" required bind:value={physicalTotal} />
            </label>
          {/if}
          <label>Istruzione dell’oggetto <textarea maxlength="600" required bind:value={instruction}></textarea></label>
        {:else if pending.kind === 'control'}
          <label>Totale fisico di Carisma contro CD {pending.item.controlDc}
            <input type="number" min="-1000" max="1000" step="1" required bind:value={physicalTotal} />
          </label>
        {:else}
          <p>Confermi la nuova alba al tavolo per {pending.item.name}?</p>
        {/if}
        <div class="actions">
          <button type="submit" class="shell-button" disabled={busy}>Conferma</button>
          <button type="button" class="shell-button shell-plain" disabled={busy} onclick={() => pending = null}>Annulla</button>
        </div>
      </form>
    {/if}
  </details>
{/if}

<style>
  .sentient-casts{border-block:1px solid var(--line);margin-block:1rem}
  summary{cursor:pointer;padding:.7rem 0;color:var(--text);font-weight:620}
  .row{display:grid;gap:.45rem;padding:.65rem 0;border-block-start:1px solid var(--line)}
  .facts{color:var(--muted)}
  p{margin:0}
  .actions{display:flex;align-items:center;gap:.5rem;flex-wrap:wrap}
  label{display:grid;gap:.25rem;max-width:28rem}
</style>
