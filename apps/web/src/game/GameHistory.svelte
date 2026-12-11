<script lang="ts">
  import { onDestroy, untrack } from 'svelte';
  import { campaignDate, campaignPath } from '../campaigns/api';
  import { latestRequest } from '../campaigns/view';
  import { ApiError, api, errorMessage } from '../ui/api';
  import { damageTypes, defenseKinds, hpInteger, ruleModes } from './hp-model';
  import type { DamageResolution, DefenseKind, RuleMode } from './hp-model';

  import Balances from './rest/Balances.svelte';
  import { choiceName, restName, type Delta, type RestKind } from './rest/model';
  import type { ExhaustionCause, ExhaustionExposure } from './effects-api';
  import { exhaustionCauseLabels, exhaustionExposureLabels } from './runtime/effect-model';
  import type { RuntimeResource } from './runtime-api';

  type HistoryState = Delta & {
    name?: string | null;
    restKind?: RestKind;
    pendingChoices?: number;
    overrideReason?: string;
    resolution?: {kind: keyof typeof choiceName | 'skip'; classesChanged?:number; result?:number; results?:number[]; rolls?:{result:number}[]};

    mode?: RuleMode;
    field?: string;
    amount?: number;
    totalDamage?: number;
    parts?: DamageResolution[];
    absorbedTemporary?: number;
    excessDamage?: number;
    overridden?: boolean;
    life?: { state: keyof typeof lifeLabels; successes: number; failures: number };
    natural?: number;
    total?: number;
    critical?: boolean;
    circumstance?: string;
    dc?: number;
    exhaustionLevel?: number | null;
    attribution?: {exposure?: ExhaustionExposure; resolvedCause?: ExhaustionCause; physicalTotal?: number | null};
    resourceId?: string;
    current?: number;
    maximum?: number;
    available?: boolean;
    excess?: boolean;
    resource?: {current: number; maximum: number};
    tableEvent?: 'twoHandedWeaponAttack';
    abilitiesEnded?: number;
  };
  type Entry = {
    id: string;
    kind: string;
    schemaVersion: number;
    occurredAt: string;
    campaignId: string;
    characterId?: string;
    before?: HistoryState;
    after?: HistoryState;
  };
  type Page = {events: Entry[]; nextCursor: string | null};
  let {campaignId, characterId, revision, resources = []}: {campaignId: string; characterId: string; revision: number; resources?:RuntimeResource[]} = $props();
  let open = $state(false);
  let loading = $state(false);
  let entries = $state.raw<Entry[]>([]);
  let nextCursor = $state<string | null>(null);
  let problem = $state('');
  let loaded = $state<{campaignId: string; characterId: string; revision: number} | null>(null);
  const ready = $derived(loaded?.campaignId === campaignId && loaded?.characterId === characterId && loaded?.revision === revision);
  const requests = latestRequest();
  const eventLabels: Record<string, string> = {
    'rest.declared': 'Riposo dichiarato',
    'rest.choice_resolved': 'Scelta di riposo completata',
    'rest.choice_skipped': 'Scelta di riposo saltata',
    'hp.current_corrected': 'PF correnti corretti',
    'hp.maximum_corrected': 'PF massimi corretti',
    'hp.temporary_corrected': 'PF temporanei corretti',
    'hp.healed': 'Cura ricevuta',
    'hp.damaged': 'Danno subito',
    'hp.death_save_recorded': 'Tiro salvezza contro morte',
    'hp.death_saves_corrected': 'Tiri contro morte corretti',
    'character.death.declare': 'Morte in attesa di conferma',
    'character.death.reverse': 'Dichiarazione di morte revocata',
    'character.death.finalize': 'Morte confermata e personaggio archiviato',
    'character.resurrected': 'Resurrezione registrata',
    'character.exhaustion_exposure_recorded': 'Circostanza di Esaurimento registrata',
    'character.exhaustion_cause_resolved': 'Causa di Esaurimento risolta',
    'narrative.roll.concentration_environment': 'Tiro ambientale di concentrazione',
    'character.hit_dice.transcribed': 'Dadi vita trascritti',
    'hp.temporary_granted': 'PF temporanei concessi',
    'hp.rules_configured': 'Calcolo dei danni aggiornato',
    'character.disclosure.granted': 'Dato divulgato',
    'character.disclosure.revoked': 'Divulgazione revocata',
    'character.illustration.updated': 'Illustrazione della scheda aggiornata',
    'character.illustration.reframed': 'Punto focale dell’illustrazione aggiornato',
    'character.illustration.removed': 'Illustrazione della scheda rimossa',
    'character.resource_spent': 'Risorsa utilizzata',
    'character.resource_recovered': 'Risorsa recuperata',
    'character.resource_corrected': 'Risorsa corretta',
    'character.resource_converted': 'Conversione di risorse',
    'character.resource_conversion_recovered': 'Conversione recuperata',
    'character.resource_ability_used': 'Risorsa recuperata tramite capacità',
    'character.resource_ability_rearmed': 'Uso della capacità ripristinato',
    'character.inspiration_granted': 'Ispirazione eroica concessa',
    'character.inspiration_spent': 'Ispirazione eroica utilizzata',
    'character.inspiration_assigned': 'Ispirazione in eccedenza assegnata',
    'character.inspiration_received': 'Ispirazione eroica ricevuta',
    'character.inspiration_discarded': 'Ispirazione in eccedenza scartata',
    'character.effect_applied': 'Effetto applicato',
    'character.effect_corrected': 'Effetto corretto',
    'character.effect_ended': 'Effetto terminato',
    'character.item_curse_lifted': 'Maledizione rimossa',
    'character.item_curses_lifted': 'Maledizioni rimosse dal lancio',
    'combat.attack_attracted': 'Bersaglio imposto dalla maledizione',
    'inventory.item_curse_attested': 'Maledizione attestata',
    'character.favorite_changed': 'Preferito offensivo aggiornato',
    'character.ability_activated': 'Capacità attivata',
    'character.ability_ended': 'Capacità terminata',
  };
  const lifeLabels = {
    healthy: 'In vita',
    dying: 'Tiri salvezza contro morte',
    stable: 'Stabilizzato',
    pending: 'Morte in attesa di conferma',
    finalized: 'Morte confermata',
  };
  const disclosureLabels: Record<string, string> = {name: 'Nome', illustration: 'Illustrazione', class: 'Classe', level: 'Livello'};

  onDestroy(requests.cancel);

  function clear() {
    entries = [];
    nextCursor = null;
    loaded = null;
  }

  async function load(before?: string) {
    const request = requests.begin();
    const target = {campaignId, characterId, revision};
    if (!before) clear();
    loading = true;
    problem = '';
    const query = new URLSearchParams({characterId});
    if (before) query.set('before', before);
    try {
      const page = await api<Page>(`${campaignPath(campaignId)}/history?${query}`, {signal: request.signal});
      if (!request.current() || !open || target.revision !== revision || target.campaignId !== campaignId || target.characterId !== characterId) return;
      const known = new Set(entries.map(entry => entry.id));
      entries = [...entries, ...page.events.filter(entry =>
        entry.characterId === target.characterId && entry.campaignId === target.campaignId && !known.has(entry.id))];
      nextCursor = page.nextCursor;
      loaded = target;
    } catch (error) {
      if (!request.current()) return;
      if (error instanceof ApiError && [401, 403, 404].includes(error.status)) clear();
      problem = errorMessage(error, 'Impossibile caricare la cronologia di gioco.');
    } finally {
      if (request.current()) loading = false;
    }
  }

  $effect(() => {
    void campaignId;
    void characterId;
    void revision;
    if (open) untrack(() => void load());
    else {
      requests.cancel();
      clear();
    }
  });

  function amountLabel(entry: Entry, after: HistoryState) {
    if (!hpInteger(after.amount, 1)) return null;
    if (entry.kind === 'hp.healed') return `Cura dichiarata ${after.amount} PF`;
    if (entry.kind === 'hp.temporary_granted') return `Concessione ${after.amount} PF`;
    return null;
  }

  function defenseLabel(kind: DefenseKind) {
    return Object.hasOwn(defenseKinds, kind) ? defenseKinds[kind] : '';
  }
</script>

<details class="game-history" bind:open>
  <summary>Cronologia di gioco</summary>
  <div class="history-content" aria-busy={loading}>
    {#if problem}
      <p class="history-problem" role="alert">{problem}</p>
      <button class="shell-button shell-plain" type="button" onclick={() => load(ready ? nextCursor ?? undefined : undefined)}>Riprova</button>
    {/if}
    {#if loading && !ready}
      <p role="status">Caricamento cronologia…</p>
    {:else if ready && !entries.length}
      <p>Nessun evento di gioco registrato per questo personaggio.</p>
    {:else if ready}
      <ol class="history-entries">
        {#each entries as entry (entry.id)}
          <li>
            <div class="history-row-title">
              <strong>{Object.hasOwn(eventLabels, entry.kind) ? eventLabels[entry.kind] : 'Evento di gioco'}</strong>
              <time datetime={entry.occurredAt}>{campaignDate.format(new Date(entry.occurredAt))}</time>
            </div>
            {#if entry.schemaVersion === 1 && entry.kind.startsWith('hp.') && Object.hasOwn(eventLabels, entry.kind) && entry.after}
              {@const before = entry.before}
              {@const after = entry.after}
              {@const amount = amountLabel(entry, after)}
              {#if before?.hitPoints && after.hitPoints}
                <p class="history-hp">
                  PF {before.hitPoints.current} / {before.hitPoints.maximum} → {after.hitPoints.current} / {after.hitPoints.maximum}
                  {#if before.hitPoints.temporary || after.hitPoints.temporary}
                    <span>PF temporanei {before.hitPoints.temporary} → {after.hitPoints.temporary}</span>
                  {/if}
                </p>
              {/if}
              {#if amount}<p>{amount}</p>{/if}
              {#if entry.kind === 'hp.death_save_recorded' && after.natural !== undefined && after.total !== undefined}
                <p>D20 naturale {after.natural} · Totale {after.total}</p>
              {/if}
              {#if after.life && (after.life.state !== before?.life?.state || after.life.successes !== before?.life?.successes || after.life.failures !== before?.life?.failures)}
                <p>{lifeLabels[after.life.state]}
                  {#if after.life.state === 'dying' || after.life.state === 'pending'}
                    · Successi {after.life.successes}/3 · Fallimenti {after.life.failures}/3
                  {/if}
                </p>
              {/if}
              {#if entry.kind === 'hp.rules_configured' && after.mode && Object.hasOwn(ruleModes, after.mode)}
                <p>{before?.mode && Object.hasOwn(ruleModes, before.mode) ? `${ruleModes[before.mode]} → ` : ''}{ruleModes[after.mode]}</p>
              {/if}
              {#if entry.kind === 'hp.damaged'}
                {#if after.critical}<p>Colpo critico</p>{/if}
                {#if after.overridden}<p>Valori finali decisi dal Dungeon Master</p>{/if}
                {#if after.parts?.length}
                  <ul class="history-parts">
                    {#each after.parts as part, index (`${index}-${part.damageType}`)}
                      <li>
                        {damageTypes[part.damageType ?? 'generic']}
                        <span class="history-number">{part.originalAmount === null ? '' : `${part.originalAmount} → `}{part.finalAmount}</span>
                        {#if part.appliedDefenses.length} · {part.appliedDefenses.map(defenseLabel).filter(Boolean).join(', ')}{/if}
                      </li>
                    {/each}
                  </ul>
                {/if}
                {#if after.absorbedTemporary}<p>{after.absorbedTemporary} danni assorbiti dai PF temporanei</p>{/if}
                {#if after.excessDamage}<p>{after.excessDamage} danni eccedenti</p>{/if}
              {/if}
            {:else if entry.schemaVersion === 1 && entry.kind === 'character.resurrected' && entry.after?.hitPoints}
              <p>PF al ritorno {entry.after.hitPoints.current} / {entry.after.hitPoints.maximum}.</p>
              {#if entry.before?.exhaustionLevel !== entry.after.exhaustionLevel}
                <p>Esaurimento {entry.before?.exhaustionLevel ?? 0} → {entry.after.exhaustionLevel ?? 0}</p>
              {/if}
              {#if entry.after.circumstance}<p>{entry.after.circumstance}</p>{/if}
            {:else if entry.schemaVersion === 1 && entry.kind.startsWith('character.exhaustion_') && entry.after?.attribution}
              {@const {exposure, resolvedCause, physicalTotal} = entry.after.attribution}
              {#if exposure && Object.hasOwn(exhaustionExposureLabels, exposure)}<p>{exhaustionExposureLabels[exposure]}</p>{/if}
              {#if resolvedCause && Object.hasOwn(exhaustionCauseLabels, resolvedCause)}<p>{exhaustionCauseLabels[resolvedCause]}</p>{/if}
              {#if physicalTotal != null}<p>Totale fisico · {physicalTotal}</p>{/if}
              {#if (entry.before?.exhaustionLevel ?? 0) !== (entry.after.exhaustionLevel ?? 0)}
                <p>Esaurimento {entry.before?.exhaustionLevel ?? 0} → {entry.after.exhaustionLevel ?? 0}</p>
              {/if}
            {:else if entry.schemaVersion === 1 && entry.kind === 'narrative.roll.concentration_environment' && entry.after?.dc}
              <p>CD {entry.after.dc}</p>
              {#if entry.after.circumstance}<p>{entry.after.circumstance}</p>{/if}
            {:else if entry.schemaVersion === 1 && entry.kind.startsWith('rest.') && entry.after?.restKind}
              {@const after = entry.after}
              <p>{restName[entry.after.restKind]}{#if after.pendingChoices !== undefined} · {after.pendingChoices ? 'Scelte in sospeso: ' + after.pendingChoices : 'Completato'}{/if}</p>
              {#if after.overrideReason}<p>Deroga · {after.overrideReason}</p>{/if}
              {#if after.resolution && after.resolution.kind !== 'skip'}
                <p>{choiceName[after.resolution.kind]}
                  {#if after.resolution.classesChanged} · Classi aggiornate {after.resolution.classesChanged}{/if}
                  {#if after.resolution.rolls?.length} · Risultati {after.resolution.rolls.map(roll => roll.result).join(' · ')}{/if}
                  {#if after.resolution.kind === 'restSong' && after.resolution.result != null} · Risultato {after.resolution.result}{/if}
                </p>
              {/if}
              {#if entry.before && (after.hitPoints || after.resources?.length || after.portent || after.inspiration || after.wildShapeToSlotUsed != null || after.restReductions || after.usedResourceRecoveries)}
                <Balances changes={{before:entry.before, after}} {resources} />
              {/if}
            {:else if entry.schemaVersion === 1 && entry.kind.startsWith('character.disclosure.') && entry.after?.field && Object.hasOwn(disclosureLabels, entry.after.field)}
              <p>{disclosureLabels[entry.after.field]}</p>
            {:else if entry.schemaVersion === 1 && entry.kind.startsWith('character.resource_')}
              {#if entry.before?.resourceId && entry.after?.resourceId === entry.before.resourceId}
                <p>{entry.before.current} / {entry.before.maximum} → {entry.after.current} / {entry.after.maximum}</p>
              {:else if entry.before?.resources && entry.after?.resources}
                {#each entry.before.resources as before (before.resourceId)}
                  {@const after = entry.after?.resources?.find(row => row.resourceId === before.resourceId)}
                  {#if after}<p>{before.current} / {before.maximum} → {after.current} / {after.maximum}</p>{/if}
                {/each}
              {/if}
            {:else if entry.schemaVersion === 1 && entry.kind.startsWith('character.effect_')}
              {@const name = entry.kind === 'character.effect_ended' ? entry.before?.name : entry.after?.name}
              {#if name}<p>{name}</p>{/if}
            {:else if entry.schemaVersion === 1 && entry.kind === 'character.ability_activated' && entry.before?.resource && entry.after?.resource}
              <p>Utilizzi {entry.before.resource.current} / {entry.before.resource.maximum} → {entry.after.resource.current} / {entry.after.resource.maximum}</p>
            {:else if entry.schemaVersion === 1 && entry.kind === 'character.ability_ended' && entry.after?.tableEvent === 'twoHandedWeaponAttack'}
              <p>Attacco con un’arma impugnata a due mani.</p>
            {:else if entry.schemaVersion === 1 && entry.kind.startsWith('character.inspiration_') && entry.after}
              <p>{entry.after.available ? 'Disponibile' : 'Assente'}{entry.after.excess ? ' · Concessione in eccedenza' : ''}</p>
            {/if}
            {#if entry.schemaVersion === 1 && entry.after?.abilitiesEnded}
              <p>Capacità terminate · {entry.after.abilitiesEnded}</p>
            {/if}
          </li>
        {/each}
      </ol>
      {#if nextCursor && !problem}
        <button class="shell-button shell-plain" type="button" disabled={loading}
          onclick={() => load(nextCursor ?? undefined)}>Carica eventi precedenti</button>
      {/if}
    {/if}
  </div>
</details>

<style>
  .game-history { border-block: 1px solid var(--border); }
  summary { align-content: center; min-block-size: var(--control-min); cursor: pointer; color: var(--ink); font: var(--subsection-size) / var(--subsection-line-height) var(--heading); }
  .history-content { display: grid; justify-items: start; gap: var(--space-2); padding-block-end: var(--space-2); }
  p, time, .history-parts { color: var(--muted); font-size: var(--caption-size); }
  p { margin: 0; }
  .history-problem { color: var(--error); }
  .history-entries { inline-size: 100%; list-style: none; margin: 0; padding: 0; }
  .history-entries > li { display: grid; gap: var(--space-1); border-block-start: 1px solid var(--border); padding-block: var(--density-padding); }
  .history-row-title, .history-hp { display: flex; flex-wrap: wrap; align-items: baseline; gap: var(--space-1) var(--space-3); }
  .history-hp, .history-number { font-variant-numeric: var(--numeric); }
  .history-parts { margin: 0; padding-inline-start: var(--space-5); }
</style>
