<script lang="ts">
  import { onDestroy } from 'svelte';
  import { latestRequest } from '../campaigns/view';
  import { combatError, readEncounterLog } from './api';
  import type { Encounter, LogEvent } from './model';

  let { campaignId, encounter }: { campaignId: string; encounter: Encounter } = $props();
  const labels: Record<string, string> = {
    'encounter.started': 'Incontro preparato', 'session.ended': 'Incontro concluso con la sessione',
    'initiative.result': 'Risposta all’iniziativa', 'turn.started': 'Inizio turno', 'turn.ended': 'Fine turno',
    'round.started': 'Inizio round', 'turn.skipped': 'Turno saltato', 'effect.transition': 'Durata aggiornata', requestInitiative: 'Iniziativa richiesta',
    cancelInitiative:'Raccolta annullata', initiative:'Totale di iniziativa registrato', startTurns:'Combattimento avviato',
    nextTurn:'Turno avanzato', previousTurn:'Turno corretto', skipTurn:'Turno saltato', correctRound:'Round corretto',
    turnStart:'Inizio turno', turnEnd:'Fine turno', roundStart:'Inizio round', reorder:'Ordine modificato',
    regroup:'Gruppo modificato', reinforce:'Rinforzi aggiunti', remove:'Partecipante rimosso', rename:'Partecipante rinominato',
    visibility:'Visibilità aggiornata', setMode:'Modalità aggiornata', conclude:'Incontro concluso',
    chooseSceneBranch:'Ramo di scena scelto', applyVehicleDamage:'Danno al veicolo registrato', operateSiegeWeapon:'Azione dell’arma d’assedio registrata',
    attestMountedPosition:'Posizione in sella registrata',
    economy:'Utilizzo registrato', configureEconomy:'Disponibilità configurate', creatureHp:'Punti ferita aggiornati',
    advanceSurvivor:'Sopravvissuto avanzato', chooseSurvivorTalent:'Talento del sopravvissuto registrato', creatureLife:'Stato vitale aggiornato', condition:'Condizioni aggiornate', anchorEffect:'Durata ancorata',
    resumeEffect:'Conteggio ripreso', endEffect:'Effetto terminato', effectExpired:'Effetto scaduto', effectSuspend:'Conteggio sospeso',
    moveCreatureSphere:'Movimento della sfera infuocata', resolveCreatureSphereEnd:'Sfera infuocata a fine turno',
    resolveCreatureEffectSave:'Tiro salvezza di fine turno',
    grantHelp:'Aiuto concesso', withdrawHelp:'Aiuto ritirato', 'help.used':'Aiuto utilizzato', 'help.expired':'Aiuto scaduto',
    openLegendaryWindow:'Finestra leggendaria aperta', closeLegendaryWindow:'Finestra leggendaria chiusa',
    useRecharge:'Uso registrato', rollRecharge:'Ricarica a dado', correctRecharge:'Ricarica corretta',
    attestState:'Stato della creatura aggiornato', recover:'Riposo della creatura', recordPhaseTime:'Durata della fase aggiornata',
    useLegendary:'Azione leggendaria', usePhysicalAttack:'Attacco fisico registrato',
    correctLegendary:'Usi leggendari corretti', setLair:'Contesto della tana aggiornato',
    'hp.current_corrected': 'PF correnti corretti', 'hp.maximum_corrected': 'PF massimi corretti',
    'hp.temporary_corrected': 'PF temporanei corretti', 'hp.temporary_granted': 'PF temporanei concessi',
    'hp.healed': 'Cura ricevuta', 'hp.damaged': 'Danno subito', 'hp.rules_configured': 'Calcolo dei danni aggiornato',
    'hp.death_save_recorded': 'Tiro salvezza contro morte', 'hp.death_saves_corrected': 'Tiri contro morte corretti',
    'character.death.declare': 'Morte in attesa di conferma', 'character.death.reverse': 'Dichiarazione di morte revocata',
    'character.death.finalize': 'Morte confermata',
    'character.resource_spent': 'Risorsa utilizzata', 'character.resource_recovered': 'Risorsa recuperata',
    'character.resource_corrected': 'Risorsa corretta', 'character.resource_converted': 'Conversione di risorse',
    'character.resource_conversion_recovered': 'Conversione recuperata',
    'character.inspiration_granted': 'Ispirazione eroica concessa', 'character.inspiration_spent': 'Ispirazione eroica utilizzata',
    'character.inspiration_assigned': 'Ispirazione in eccedenza assegnata',
    'character.inspiration_received': 'Ispirazione eroica ricevuta', 'character.inspiration_discarded': 'Ispirazione in eccedenza scartata',
  };
  const time = new Intl.DateTimeFormat('it-IT', {hour:'2-digit', minute:'2-digit', second:'2-digit'});
  const request = latestRequest();
  let older = $state<LogEvent[]>([]);
  let next = $state<number | null>();
  let error = $state('');
  let busy = $state(false);
  const items = $derived.by(() => {
    const seen = new Set<string>();
    return [...(encounter.log ?? []), ...older].filter(item => {
      const key = item.id ?? JSON.stringify(item);
      if (seen.has(key)) return false;
      seen.add(key);
      return true;
    });
  });
  const hasMore = $derived(next !== null && (encounter.log?.length ?? 0) >= 30);
  onDestroy(request.cancel);

  function label(item: LogEvent) {
    const data = asDetail(item);
    const operation = data.operation === 'creatureAction' ? data.action : data.operation;
    const bare = typeof operation === 'string' ? operation : item.kind.replace(/^combat\./, '');
    const key = bare.replace(/\.([a-z])/g, (_, letter: string) => letter.toUpperCase());
    return labels[bare] ?? labels[key] ?? 'Evento di combattimento';
  }

  function fields(value: unknown): Record<string, unknown> {
    return value !== null && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : {};
  }

  function asDetail(item: LogEvent) {
    return fields(item.detail);
  }

  function balance(state: Record<string, unknown>) {
    if (typeof state.current === 'number' && typeof state.maximum === 'number') return `${state.current}/${state.maximum}`;
  }

  function changes(data: Record<string, unknown>) {
    const before = fields(data.before);
    const after = fields(data.after);
    const oldHp = fields(before.hitPoints);
    const newHp = fields(after.hitPoints);
    const lines: string[] = [];
    function show(label: string, previous: string | number | undefined, current: string | number | undefined) {
      if (previous !== undefined && current !== undefined && previous !== current) lines.push(`${label} ${previous} → ${current}`);
    }
    show('PF', balance(oldHp), balance(newHp));
    if (data.operation === 'applyVehicleDamage' || data.operation === 'operateSiegeWeapon') {
      const step = fields(data.weaponAction);
      const result = fields(data.result ?? step.result);
      if (step.kind === 'load') lines.push('Arma caricata');
      if (step.kind === 'aim') lines.push('Bersaglio in mira');
      if (step.kind === 'fire') lines.push(step.critical ? 'Colpo critico' : step.hit ? 'Colpo a segno' : 'Colpo mancato');
      if (result.superficial) lines.push('Danno sotto soglia');
      if (typeof result.before === 'number' && typeof result.after === 'number') show('PF', result.before, result.after);
    }
    if (data.operation === 'advanceSurvivor') {
      const number = (value: unknown) => typeof value === 'number' ? value : undefined;
      const dice = (state: Record<string, unknown>) => {
        const { count, sides } = fields(state.hitDice);
        if (typeof count === 'number' && typeof sides === 'number') return `${count}d${sides}`;
      };
      show('Livello', number(before.level), number(after.level));
      show('PF massimi', number(before.maxHp), number(after.maxHp));
      show('Dadi Vita', dice(before), dice(after));
      if (typeof data.hitDieResult === 'number') lines.push(`Dado fisico ${data.hitDieResult}`);
    }
    show('PF temporanei', typeof oldHp.temporary === 'number' ? oldHp.temporary : undefined,
      typeof newHp.temporary === 'number' ? newHp.temporary : undefined);
    const phase = fields(after.phase);
    if (typeof phase.name === 'string') lines.push(`${phase.name} · ${phase.restoredHp} PF`);
    if (typeof after.totalDamage === 'number') lines.push(`Danno ${after.totalDamage} PF`);
    if (typeof after.natural === 'number' && typeof after.total === 'number') lines.push(`D20 naturale ${after.natural} · Totale ${after.total}`);
    if (typeof before.resourceId === 'string' && before.resourceId === after.resourceId) {
      show('Saldo', balance(before), balance(after));
    }
    if (Array.isArray(before.resources) && Array.isArray(after.resources)) {
      const current = new Map(after.resources.map(resource => [fields(resource).resourceId, fields(resource)]));
      for (const resource of before.resources.map(fields)) {
        show('Saldo', balance(resource), balance(current.get(resource.resourceId) ?? {}));
      }
    }
    return lines;
  }

  function savingThrows(data: Record<string, unknown>) {
    const group = fields(data.physicalSave ?? data.ram ?? data.result);
    const rows = Array.isArray(group.results) ? group.results.map(fields) : [data];
    return rows.flatMap(row => {
      const result = fields(row.savingThrow);
      const name = encounter.participants.find(participant => participant.id === row.targetId)?.name;
      if (row.automaticFailure === true) return [[name, 'Fallimento automatico'].filter(Boolean).join(' · ')];
      if (typeof result.total !== 'number') return [];
      const dice = Array.isArray(result.bonusDice) ? result.bonusDice.map(fields).flatMap(die =>
        typeof die.count === 'number' && typeof die.sides === 'number'
          ? [`${die.sign === 'subtract' ? '−' : '+'}${die.count}d${die.sides}`] : []) : [];
      const mode = result.mode === 'advantage' ? 'Vantaggio' : result.mode === 'disadvantage' ? 'Svantaggio' : undefined;
      const success = row.success ?? row.succeeded;
      return [[name, `TS ${result.total}`, success === true ? 'Riuscito' : success === false ? 'Fallito' : undefined,
        mode, ...dice].filter(Boolean).join(' · ')];
    });
  }

  function detail(item: LogEvent) {
    if (typeof item.detail === 'string') return item.detail;
    const data = asDetail(item);
    const id = typeof data.participantId === 'string' ? data.participantId : undefined;
    const rowId = typeof data.rowId === 'string' ? data.rowId : undefined;
    const name = typeof data.name === 'string' ? data.name : encounter.participants.find(p => p.id === id)?.name
      ?? encounter.rows.find(row => row.id === rowId)?.name;
    return [
      name, typeof data.round === 'number' && data.round > 0 ? 'Round ' + data.round : undefined,
      typeof data.actionName === 'string' ? data.actionName : undefined,
      typeof data.face === 'number' ? `d6 ${data.face} · ${data.recharged === true || data.after === true ? 'Ricaricata' : 'Non ricaricata'}` : undefined,
      typeof data.before === 'number' && typeof data.after === 'number' ? `Saldo ${data.before} → ${data.after}` : undefined,
      typeof data.amount === 'number' ? String(data.amount) : undefined,
      typeof data.total === 'number' && !data.savingThrow ? 'Totale ' + data.total : undefined,
      ...savingThrows(data), ...changes(data), typeof data.reason === 'string' ? data.reason : undefined,
    ].filter(Boolean).join(' · ');
  }

  async function more() {
    if (busy) return;
    const current = request.begin();
    busy = true;
    error = '';
    try {
      const result = await readEncounterLog(campaignId, encounter.id, next ?? (encounter.log?.length ?? 0), current.signal);
      if (!current.current()) return;
      older = [...older, ...result.items];
      next = result.nextOffset ?? null;
    } catch (reason) {
      if (current.current()) error = combatError(reason, 'Registro non disponibile.');
    } finally {
      if (current.current()) busy = false;
    }
  }
</script>

{#if items.length}
  <ol class="cb-list cb-log-items">
    {#each items as item}
      {@const summary = detail(item)}
      <li><div><strong>{label(item)}</strong>{#if summary}<p>{summary}</p>{/if}</div>
        {#if item.at && Number.isFinite(Date.parse(item.at))}<time datetime={item.at}>{time.format(new Date(item.at))}</time>{/if}
      </li>
    {/each}
  </ol>
{:else}
  <p class="shell-hint">Gli eventi dell’incontro appariranno qui.</p>
{/if}
{#if error}<p class="shell-alert" role="alert">{error}</p>{/if}
{#if hasMore}<button type="button" class="shell-button" disabled={busy} onclick={more}>Eventi precedenti</button>{/if}

<style>
  .cb-log-items li { display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: .45rem; align-items: baseline; padding-block: .48rem; }
  .cb-log-items strong { font-size: .86rem; }
  .cb-log-items p { color: var(--muted); font-size: .78rem; margin: .15rem 0 0; overflow-wrap: anywhere; }
  .cb-log-items time { color: var(--muted); font-size: .7rem; font-variant-numeric: tabular-nums; }
</style>
