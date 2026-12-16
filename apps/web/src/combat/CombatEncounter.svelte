<script lang="ts">
  import { tick, untrack } from 'svelte';
  import { type Person } from '../campaigns/api';
  import CompanionDialog from '../game/runtime/CompanionDialog.svelte';
  import NumberKeypad from '../game/runtime/NumberKeypad.svelte';
  import { advantages } from '../narrative/rolls';
  import Icon from '../ui/Icon.svelte';
  import { combatError, readEncounter } from './api';
  import CombatCommandStatus from './CombatCommandStatus.svelte';
  import CombatDetails from './CombatDetails.svelte';
  import CombatCreatedObjects from './CombatCreatedObjects.svelte';
  import CombatLog from './CombatLog.svelte';
  import CombatRolls from './CombatRolls.svelte';
  import CombatSummons from './CombatSummons.svelte';
  import CombatVehicles from './CombatVehicles.svelte';
  import CombatMounts from './CombatMounts.svelte';
  import BoundCreatureCalls from './BoundCreatureCalls.svelte';
  import CreatureFields from './CreatureFields.svelte';
  import CreaturePicker from './CreaturePicker.svelte';
  import { combatModes, combatPhases, creatureKinds, defaultVisibility, visibilityLabels,
    type CombatMode, type CreatureSeed, type Encounter, type InitiativeRow, type Visibility } from './model';
  import type { CombatSession } from './session.svelte';

  let { campaignId, encounter, session, people, compendiumAvailable, revision, combatRevision, rollsRevision }: {
    campaignId: string; encounter: Encounter; session: CombatSession; people: Person[]; compendiumAvailable: boolean;
    revision: number; combatRevision: number; rollsRevision: number;
  } = $props();

  type Operation = 'initiative' | 'requestInitiative' | 'cancelInitiative' | 'reorder' | 'correctRound' | 'skipTurn'
    | 'reinforce' | 'returnCreature' | 'conclude' | 'visibility' | 'regroup' | 'control' | 'remove' | 'rename' | 'setMode';
  const operationLabels: Record<Operation, string> = {
    initiative: 'Totale di iniziativa', requestInitiative: 'Tirate iniziativa', cancelInitiative: 'Annulla raccolta',
    reorder: 'Ordine di iniziativa', correctRound: 'Correggi round', skipTurn: 'Salta il prossimo turno',
    reinforce: 'Aggiungi rinforzi', returnCreature: 'Richiama una creatura', conclude: 'Concludi incontro', visibility: 'Visibilità del partecipante',
    regroup: 'Gruppo di iniziativa', control: 'Controllo della creatura', remove: 'Rimuovi partecipante', rename: 'Rinomina partecipante', setMode: 'Visibilità dell’iniziativa',
  };
  const modeHelp: Record<CombatMode, string> = {
    public: 'L’iniziativa delle creature autorizzate è visibile dall’inizio.',
    discover: 'L’iniziativa delle creature autorizzate compare dal loro primo turno effettivo.',
    hidden: 'Le righe dei nemici restano riservate al Dungeon Master.',
  };
  const newCreature = (): CreatureSeed => ({ name:'', kind:'enemy', quantity:1, maxHp:1, armorClass:10, speedFeet:30, visibility:{ ...defaultVisibility } });
  let selectedId = $state<string>();
  let tab = $state<'initiative' | 'participant' | 'log'>('initiative');
  let dialog = $state<Operation>();
  let openedRevision = $state<number>();
  let row = $state<InitiativeRow>();
  let initiative = $state<number>();
  let round = $state<number>();
  let group = $state('');
  let name = $state('');
  let visibility = $state<Visibility>({ ...defaultVisibility });
  let mode = $state<CombatMode>('discover');
  let seed = $state<CreatureSeed>(newCreature());
  let picker = $state(false);
  let reinforceMode = $state<'creature' | 'characters' | 'return'>('creature');
  let sourceEncounterId = $state('');
  let returnParticipantId = $state('');
  let controllerId = $state('');
  let returning = $state.raw<Encounter>();
  let returningError = $state('');
  let targetId = $state<string>();
  let newCharacters = $state<string[]>([]);
  let rollMode = $state<keyof typeof advantages>('normal');
  let adjustment = $state<number | undefined>(0);
  let ranks = $state<string[]>([]);
  let turnOptions = $state<HTMLDetailsElement>();
  let participantOptions = $state<HTMLDetailsElement>();
  let profile = $state<HTMLElement>();

  const participants = $derived(new Map(encounter.participants.map(participant => [participant.id, participant])));
  const activeRow = $derived(encounter.rows.find(candidate => candidate.id === encounter.currentRow));
  const selected = $derived((selectedId && participants.get(selectedId))
    || (activeRow?.members[0] && participants.get(activeRow.members[0])) || encounter.participants[0]);
  const target = $derived(targetId ? participants.get(targetId) : undefined);
  const gatheredCreatures = $derived([...(returning?.participants ?? []), ...(returning?.suspendedCreatures ?? [])].filter(participant => participant.kind !== 'character'
    && !participant.summonId && !participants.has(participant.id)));
  const running = $derived(encounter.phase === 'running');
  const rollId = $derived(encounter.rollId);
  const writing = $derived(session.busy || session.uncertain);
  const missing = $derived(encounter.rows.filter(candidate => candidate.total === null || candidate.total === undefined).length);
  const availableCharacters = $derived(people.filter(person => person.role === 'player' && person.activeCharacterId
    && !encounter.participants.some(participant => participant.characterId === person.activeCharacterId)));
  const controllers = $derived(encounter.participants.filter(participant => !!participant.characterId));
  const canRequest = $derived(!running && encounter.participants.some(participant => !!participant.characterId));

  $effect(() => {
    void rollsRevision;
    untrack(() => {
      if (encounter.participants.some(row => row.creatureActions?.retaliationCanUseMeleeHit)) {
        void session.refresh(true);
      }
    });
  });

  $effect(() => {
    const source = sourceEncounterId;
    returning = undefined;
    returningError = '';
    if (!source) return;
    const controller = new AbortController();
    void readEncounter(campaignId, source, controller.signal).then(result => {
      if (!controller.signal.aborted) returning = result;
    }).catch(error => {
      if (!controller.signal.aborted) returningError = combatError(error, 'Impossibile leggere l’incontro concluso.');
    });
    return () => controller.abort();
  });

  async function selectParticipant(id: string) {
    selectedId = id;
    tab = 'participant';
    await tick();
    if (window.matchMedia('(max-width: 760px)').matches) profile?.focus();
  }
  function open(next: Operation, target?: InitiativeRow) {
    if (writing) return;
    if (turnOptions) turnOptions.open = false;
    if (participantOptions) participantOptions.open = false;
    openedRevision = encounter.revision;
    targetId = selected?.id;
    row = target;
    initiative = target?.total ?? undefined;
    round = encounter.round;
    ranks = encounter.rows.map(candidate => candidate.id);
    group = selected?.rowId ?? '';
    name = selected?.name ?? '';
    visibility = { ...defaultVisibility, ...selected?.visibility };
    mode = encounter.mode;
    seed = newCreature();
    picker = false;
    reinforceMode = 'creature';
    sourceEncounterId = '';
    returnParticipantId = '';
    controllerId = next === 'control' ? (selected?.controller ?? '') : '';
    newCharacters = [];
    rollMode = 'normal';
    adjustment = 0;
    dialog = next;
  }
  function close() { dialog = undefined; }
  function shift(index: number, direction: -1 | 1) {
    const next = index + direction;
    if (next < 0 || next >= ranks.length) return;
    [ranks[index], ranks[next]] = [ranks[next], ranks[index]];
  }
  function payload(operation: Operation): object {
    switch (operation) {
      case 'initiative': return { rowId: row?.id, total: initiative };
      case 'requestInitiative': return { mode: rollMode, adjustment: adjustment ?? 0 };
      case 'reorder': return { rows: [...ranks] };
      case 'correctRound': return { round };
      case 'reinforce': return reinforceMode === 'characters' ? { characters: [...newCharacters] } : { creatures: [$state.snapshot(seed)] };
      case 'returnCreature': return { sourceEncounterId, participantId: returnParticipantId, controller: controllerId || null };
      case 'control': return { participantId: targetId, controller: controllerId || null };
      case 'visibility': return { participantId: targetId, visibility: $state.snapshot(visibility) };
      case 'regroup': return { participantId: targetId, rowId: group || undefined };
      case 'rename': return { participantId: targetId, name: name.trim() };
      case 'remove': return { participantId: targetId };
      case 'setMode': return { mode };
      default: return {};
    }
  }
  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!dialog) return;
    const kind = dialog === 'reinforce' && reinforceMode === 'return' ? 'returnCreature' : dialog;
    if (await session.command(kind, payload(kind), openedRevision)) close();
  }
</script>

<section class="cb-encounter" aria-label="Incontro attivo" data-combat-revision={encounter.revision}>
  <header class="cb-banner">
    <div>
      <h3>{encounter.title}</h3>
      <p>{combatPhases[encounter.phase]}{running ? ' · Round ' + encounter.round : ''}</p>
    </div>
    <div class="cb-actions cb-encounter-actions">
      <button type="button" class="shell-button" title={modeHelp[encounter.mode]} disabled={writing} onclick={() => open('setMode')}>
        <Icon name={encounter.mode === 'hidden' ? 'eye-off' : 'eye'} size={18} /> {combatModes[encounter.mode]}
      </button>
      <button type="button" class="shell-button" disabled={writing} onclick={() => open('reinforce')}><Icon name="plus" size={18} /> Rinforzi</button>
      <CombatMounts {encounter} {session} />
      {#if compendiumAvailable}<CombatSummons {campaignId} {encounter} {session} {combatRevision} catalogRevision={revision} />{/if}
      <button type="button" class="shell-button" disabled={writing} onclick={() => open('conclude')}>Concludi</button>
    </div>
  </header>

  <BoundCreatureCalls {encounter} {session} />
  <CombatVehicles {encounter} {session} />
  <CombatCreatedObjects {encounter} {session} />

  {#if !running}
    <div class="cb-preparation">
      <div>
        <strong>{missing ? missing + (missing === 1 ? ' totale da registrare' : ' totali da registrare') : 'Iniziative pronte'}</strong>
        <p class="shell-hint">Il totale include già il modificatore. Per le creature, inseriscilo dall’ordine di iniziativa.</p>
      </div>
      <div class="cb-actions">
        {#if canRequest && !encounter.rollId}<button type="button" class="shell-button" disabled={writing} onclick={() => open('requestInitiative')}>Tirate iniziativa</button>
        {:else if encounter.rollId}<button type="button" class="shell-button" disabled={writing} onclick={() => open('cancelInitiative')}>Annulla raccolta</button>{/if}
        <button type="button" class="shell-button shell-primary" disabled={writing || missing > 0 || !encounter.rows.length}
          onclick={() => session.command('startTurns')}>Inizia i turni</button>
      </div>
    </div>
  {/if}

  {#if encounter.legendaryWindow}
    {@const window = encounter.legendaryWindow}
    <section class="cb-preparation" aria-label="Finestra leggendaria">
      <div>
        <strong>Azioni leggendarie</strong>
        {#if window.name}<p class="shell-hint">Fine del turno di {window.name}</p>{/if}
      </div>
      <div class="cb-actions">
        {#each encounter.participants.filter(p => p.creatureActions?.legendary?.actions.some(a => a.canUse)) as creature (creature.id)}
          <button type="button" class="shell-button" onclick={() => selectParticipant(creature.id)}>{creature.name}</button>
        {/each}
        <button type="button" class="shell-button" disabled={writing}
          onclick={() => session.command('closeLegendaryWindow', { windowId: window.id })}>Chiudi finestra</button>
      </div>
    </section>
  {:else if encounter.legendaryEnds?.length}
    <section class="cb-preparation" aria-label="Fine turno e azioni leggendarie">
      <strong>Azioni leggendarie a fine turno</strong>
      <div class="cb-actions">
        {#each encounter.legendaryEnds as member (member.id)}
          <button type="button" class="shell-button" disabled={writing}
            onclick={() => session.command('openLegendaryWindow', { participantId: member.id })}>Termina il turno di {member.name}</button>
        {/each}
      </div>
    </section>
  {/if}

  <div class="cb-mobile-tabs" aria-label="Pannelli dell’incontro">
    <button type="button" class="shell-button" aria-pressed={tab === 'initiative'} onclick={() => tab = 'initiative'}>Iniziativa</button>
    <button type="button" class="shell-button" aria-pressed={tab === 'participant'} onclick={() => tab = 'participant'}>Dettaglio</button>
    <button type="button" class="shell-button" aria-pressed={tab === 'log'} onclick={() => tab = 'log'}>Registro</button>
  </div>

  <div class="cb-active-grid" data-panel={tab}>
    <section class="cb-order" aria-label="Iniziativa">
      <div class="cb-section-heading">
        <h4>Iniziativa</h4>
        <button class="shell-button shell-plain" type="button" disabled={writing || encounter.rows.length < 2}
          onclick={() => open('reorder')}>Ordina</button>
      </div>
      {#if activeRow?.members.length && selected && !activeRow.members.includes(selected.id)}
        <button type="button" class="shell-button cb-to-current" onclick={() => selectParticipant(activeRow!.members[0])}>Vai al turno corrente</button>
      {/if}
      <ol class="cb-list cb-order-list">
        {#each encounter.rows as candidate (candidate.id)}
          {@const active = candidate.id === encounter.currentRow}
          {@const sole = candidate.members.length === 1 ? participants.get(candidate.members[0]) : undefined}
          <li class:current={active}>
            <div class="cb-order-line">
              <button type="button" class="shell-button cb-initiative-total" disabled={writing}
                aria-label={'Modifica il totale di ' + candidate.name} onclick={() => open('initiative', candidate)}>{candidate.total ?? '—'}</button>
              {#if sole}
                <button type="button" class="shell-button cb-order-pick" aria-pressed={selected?.id === sole.id}
                  onclick={() => selectParticipant(sole.id)}><span>{sole.name}</span>
                  <small>{sole.kind === 'character' ? 'Personaggio' : creatureKinds[sole.kind]}{active ? ' · Turno corrente' : ''}</small>
                </button>
              {:else}
                <details open={active || undefined} class="cb-order-group">
                  <summary><span>{candidate.name}</span><small>{candidate.members.length} partecipanti{active ? ' · Turno corrente' : ''}</small></summary>
                  <ul class="cb-list">
                    {#each candidate.members as id (id)}
                      {@const member = participants.get(id)}
                      {#if member}
                        <li><button type="button" class="shell-button cb-group-member" aria-pressed={selected?.id === id}
                          onclick={() => selectParticipant(id)}><span>{member.name}</span>
                          {#if member.hp !== undefined}<small>{member.hp} / {member.maxHp} PF</small>{/if}
                        </button></li>
                      {/if}
                    {/each}
                  </ul>
                </details>
              {/if}
            </div>
          </li>
        {/each}
      </ol>
      {#if rollId && session.view}
        <details class="cb-rolls">
          <summary>Risposte all’iniziativa</summary>
          {#key rollId}
            <CombatRolls {campaignId} {rollId} epoch={session.view.membershipEpoch}
              revision={rollsRevision} onUpdate={() => session.refresh(true)} />
          {/key}
        </details>
      {/if}
    </section>

    <section class="cb-participant" aria-label="Partecipante selezionato" tabindex="-1" bind:this={profile}>
      {#if selected}
        <div class="cb-details-tools">
          <details class="cb-menu" bind:this={participantOptions}>
            <summary><Icon name="menu" size={16} /> Gestisci partecipante</summary>
            <div class="cb-menu-actions">
              <button class="shell-button" type="button" disabled={writing} onclick={() => open('visibility')}>Visibilità</button>
              {#if selected.kind !== 'character'}
                <button class="shell-button" type="button" disabled={writing} onclick={() => open('rename')}>Rinomina</button>
                {#if !selected.summonControlLost}<button class="shell-button" type="button" disabled={writing} onclick={() => open('control')}>Controllore</button>{/if}
              {/if}
              {#if !selected.summonId}
                {#if selected.kind !== 'character'}<button class="shell-button" type="button" disabled={writing} onclick={() => open('regroup')}>Modifica gruppo</button>{/if}
                <button class="shell-button" type="button" disabled={writing} onclick={() => open('remove')}>Rimuovi dall’incontro</button>
              {/if}
            </div>
          </details>
        </div>
        {#key selected.id}
          <CombatDetails {campaignId} participant={selected} participants={encounter.participants} {session} {revision} />
        {/key}
      {:else}
        <p class="shell-hint">Seleziona un partecipante dall’iniziativa.</p>
      {/if}
    </section>

    <aside class="cb-log" aria-label="Registro dell’incontro">
      <h4>Registro</h4>
      <CombatLog {campaignId} {encounter} />
    </aside>
  </div>

  {#if running}
    <div class="cb-turn-controls">
      <button type="button" class="shell-button" disabled={writing} aria-label="Turno precedente" onclick={() => session.command('previousTurn')}><Icon name="chevron-left" size={18} /> <span class="cb-wide-turn">Turno precedente</span><span class="cb-short-turn" aria-hidden="true">Precedente</span></button>
      <div class="cb-turn-context">
        <strong>{activeRow?.name ?? 'Turno da assegnare'}</strong><small>Round {encounter.round}</small>
        <details class="cb-menu cb-turn-menu" bind:this={turnOptions}>
          <summary>Correzioni</summary>
          <div class="cb-menu-actions">
            <button type="button" class="shell-button" disabled={writing} onclick={() => open('skipTurn')}>Salta il prossimo</button>
            <button type="button" class="shell-button" disabled={writing} onclick={() => open('correctRound')}>Correggi round</button>
          </div>
        </details>
      </div>
      <button type="button" class="shell-button shell-primary" disabled={writing} aria-label="Prossimo turno" onclick={() => {
        if (!selectedId && selected) selectedId = selected.id;
        void session.command('nextTurn');
      }}><span class="cb-wide-turn">Prossimo turno</span><span class="cb-short-turn" aria-hidden="true">Successivo</span> <Icon name="chevron-right" size={18} /></button>
    </div>
  {/if}
</section>

{#if dialog}
  <CompanionDialog title={operationLabels[dialog]} busy={session.busy} onclose={close}>
    <CombatCommandStatus {session} onresolved={close} />
    {#if openedRevision !== encounter.revision && !writing}
      <p class="shell-hint">L’incontro è cambiato mentre il comando era aperto.</p>
      <button type="button" class="shell-button" onclick={() => {
        if (dialog === 'reorder') ranks = encounter.rows.map(candidate => candidate.id);
        openedRevision = encounter.revision;
      }}>Usa lo stato aggiornato</button>
    {/if}
    <form class="cb-form" onsubmit={submit}>
      {#if dialog === 'initiative'}
        <p class="cb-dialog-context">{row?.name}</p>
        <NumberKeypad label="Totale fisico, modificatore incluso" min={-2147483648} max={2147483647}
          value={initiative} onchange={value => initiative = value} />
      {:else if dialog === 'requestInitiative'}
        <p class="shell-hint">La richiesta arriva ai personaggi dell’incontro. Ogni giocatore può comunicare il proprio totale con il tastierino.</p>
        <label class="shell-field">Modalità
          <select bind:value={rollMode}>{#each Object.entries(advantages) as [key, title]}<option value={key}>{title}</option>{/each}</select>
        </label>
        <label class="shell-field">Modificatore situazionale <input type="number" min="-99" max="99" bind:value={adjustment} /></label>
      {:else if dialog === 'cancelInitiative'}
        <p class="shell-hint">Le richieste ancora in attesa verranno ritirate.</p>
      {:else if dialog === 'reorder'}
        <p class="shell-hint">Usa le frecce per correggere l’ordine o risolvere un pareggio.</p>
        <ol class="cb-list cb-ranks">
          {#each ranks as id, index (id)}
            {@const candidate = encounter.rows.find(entry => entry.id === id)}
            <li><span>{candidate?.total ?? '—'} · {candidate?.name ?? 'Partecipante rimosso'}</span>
              <button type="button" class="shell-button" aria-label={'Sposta sopra ' + candidate?.name} disabled={index === 0} onclick={() => shift(index, -1)}>↑</button>
              <button type="button" class="shell-button" aria-label={'Sposta sotto ' + candidate?.name} disabled={index === ranks.length - 1} onclick={() => shift(index, 1)}>↓</button>
            </li>
          {/each}
        </ol>
      {:else if dialog === 'correctRound'}
        <label class="shell-field">Round <input type="number" required min="1" max="99999" bind:value={round} /></label>
        <p class="shell-hint">La correzione cambia il numero mostrato e conserva i turni già elaborati.</p>
      {:else if dialog === 'skipTurn'}
        <p>Il prossimo partecipante salterà il suo turno. Il combattimento proseguirà alla riga seguente.</p>
      {:else if dialog === 'reinforce'}
        {#if availableCharacters.length || session.view?.concluded?.length}
          <label class="shell-field">Aggiungi
            <select bind:value={reinforceMode}>
              <option value="creature">Nuova creatura</option>
              {#if availableCharacters.length}<option value="characters">Personaggi</option>{/if}
              {#if session.view?.concluded?.length}<option value="return">Richiama una creatura</option>{/if}
            </select>
          </label>
        {/if}
        {#if reinforceMode === 'characters'}
          <fieldset class="cb-fieldset cb-check-list">
            <legend>Personaggi da aggiungere</legend>
            {#each availableCharacters as person (person.accountId)}
              <label class="cb-check"><input type="checkbox" value={person.activeCharacterId} bind:group={newCharacters} />
                {person.characterName ?? person.displayName}</label>
            {/each}
          </fieldset>
        {:else if reinforceMode === 'return'}
          <p class="shell-hint">Conserva PF ed effetti. Il conteggio resta sospeso.</p>
          <label class="shell-field">Incontro concluso
            <select required bind:value={sourceEncounterId} onchange={() => returnParticipantId = ''}>
              <option value="" disabled>Scegli un incontro</option>
              {#each session.view?.concluded ?? [] as entry (entry.id)}
                <option value={entry.id}>{entry.title} · Round {entry.round}</option>
              {/each}
            </select>
          </label>
          {#if returningError}<p class="shell-alert" role="alert">{returningError}</p>{/if}
          {#if returning}
            <label class="shell-field">Creatura
              <select required bind:value={returnParticipantId}>
                <option value="" disabled>{gatheredCreatures.length ? 'Scegli una creatura' : 'Nessuna creatura disponibile'}</option>
                {#each gatheredCreatures as entry (entry.id)}
                  <option value={entry.id}>{entry.name} · {entry.hp ?? '—'} / {entry.maxHp ?? '—'} PF</option>
                {/each}
              </select>
            </label>
            {@render chooseController()}
          {/if}
        {:else}
        {#if compendiumAvailable}
          <button type="button" class="shell-button" aria-expanded={picker} onclick={() => picker = !picker}>Cerca nel Compendium</button>
          {#if picker}<CreaturePicker {campaignId} onPick={picked => { seed = picked; picker = false; }} />{/if}
        {/if}
        <CreatureFields bind:seed {people} disabled={writing} reinforcement />
        {/if}
      {:else if dialog === 'conclude'}
        <p>Termina <strong>{encounter.title}</strong>. Il conteggio degli effetti ancora attivi sarà sospeso.</p>
      {:else if dialog === 'visibility'}
        <p class="cb-dialog-context">{target?.name}</p>
        <div class="cb-check-list">
          {#each Object.entries(visibilityLabels) as [key, label] (key)}
            {@const field = key as keyof Visibility}
            <label class="cb-check"><input type="checkbox" bind:checked={visibility[field]} /> {label}</label>
          {/each}
        </div>
        <p class="shell-hint">{modeHelp[encounter.mode]}</p>
      {:else if dialog === 'regroup'}
        <p class="cb-dialog-context">{target?.name}</p>
        <label class="shell-field">Riga di iniziativa
          <select bind:value={group}>
            <option value="">Turno individuale</option>
            {#each encounter.rows as target (target.id)}<option value={target.id}>{target.name}</option>{/each}
          </select>
        </label>
      {:else if dialog === 'control'}
        <p class="cb-dialog-context">{target?.name}</p>
        {@render chooseController(target?.summoner)}
        {#if !target?.summonId}<p class="shell-hint">Per condividere il turno con il controllore, usa Modifica gruppo.</p>{/if}
      {:else if dialog === 'rename'}
        <label class="shell-field">Nome <input required maxlength="140" bind:value={name} /></label>
      {:else if dialog === 'remove'}
        <p>Rimuovere <strong>{target?.name}</strong> dall’incontro?</p>
      {:else if dialog === 'setMode'}
        <label class="shell-field">Modalità
          <select bind:value={mode}>{#each Object.entries(combatModes) as [key, title]}<option value={key}>{title}</option>{/each}</select>
        </label>
        <p class="shell-hint">{modeHelp[mode]}</p>
      {/if}
      <button type="submit" class="shell-button" class:shell-primary={dialog !== 'conclude' && dialog !== 'remove'}
        class:shell-danger={dialog === 'conclude' || dialog === 'remove'} disabled={writing || openedRevision !== encounter.revision
          || (dialog === 'initiative' && (initiative === undefined || !encounter.rows.some(candidate => candidate.id === row?.id)))
          || (['visibility', 'remove', 'rename', 'regroup', 'control'].includes(dialog) && !target)
          || (dialog === 'reinforce' && (reinforceMode === 'characters' ? !newCharacters.length
            : reinforceMode === 'return' ? !returnParticipantId : !seed.name.trim()))}>
        {dialog === 'conclude' ? 'Concludi incontro' : dialog === 'reinforce' ? reinforceMode === 'return' ? 'Richiama creatura' : 'Inserisci rinforzi' : dialog === 'requestInitiative' ? 'Invia richiesta' : 'Conferma'}
      </button>
    </form>
  </CompanionDialog>
{/if}


{#snippet chooseController(summoner?: string)}
  <label class="shell-field">Controllore
    <select bind:value={controllerId}>
      <option value="">Il Dungeon Master</option>
      {#each controllers.filter(actor => !summoner || actor.characterId === summoner) as actor (actor.id)}
        <option value={actor.characterId}>{actor.name}</option>
      {/each}
    </select>
  </label>
{/snippet}
