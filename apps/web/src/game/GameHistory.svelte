<script lang="ts">
  import { onDestroy, untrack } from 'svelte';
  import { campaignDate, campaignPath } from '../campaigns/api';
  import { latestRequest } from '../campaigns/view';
  import { ApiError, api, errorMessage } from '../ui/api';
  import { damageTypes, defenseKinds, hpInteger, ruleModes } from './hp-model';
  import type { DamageResolution, DefenseKind, HitPointValues, RuleMode } from './hp-model';

  type HistoryState = {
    hitPoints?: HitPointValues;
    mode?: RuleMode;
    field?: string;
    amount?: number;
    totalDamage?: number;
    parts?: DamageResolution[];
    absorbedTemporary?: number;
    excessDamage?: number;
    overridden?: boolean;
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
  let {campaignId, characterId, revision}: {campaignId: string; characterId: string; revision: number} = $props();
  let open = $state(false);
  let loading = $state(false);
  let entries = $state.raw<Entry[]>([]);
  let nextCursor = $state<string | null>(null);
  let problem = $state('');
  let loaded = $state<{campaignId: string; characterId: string; revision: number} | null>(null);
  const ready = $derived(loaded?.campaignId === campaignId && loaded?.characterId === characterId && loaded?.revision === revision);
  const requests = latestRequest();
  const eventLabels: Record<string, string> = {
    'hp.current_corrected': 'PF correnti corretti',
    'hp.maximum_corrected': 'PF massimi corretti',
    'hp.temporary_corrected': 'PF temporanei corretti',
    'hp.healed': 'Cura ricevuta',
    'hp.damaged': 'Danno subito',
    'hp.temporary_granted': 'PF temporanei concessi',
    'hp.rules_configured': 'Calcolo dei danni aggiornato',
    'character.disclosure.granted': 'Dato divulgato',
    'character.disclosure.revoked': 'Divulgazione revocata',
    'character.illustration.updated': 'Illustrazione della scheda aggiornata',
    'character.illustration.removed': 'Illustrazione della scheda rimossa',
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
              {#if entry.kind === 'hp.rules_configured' && after.mode && Object.hasOwn(ruleModes, after.mode)}
                <p>{before?.mode && Object.hasOwn(ruleModes, before.mode) ? `${ruleModes[before.mode]} → ` : ''}{ruleModes[after.mode]}</p>
              {/if}
              {#if entry.kind === 'hp.damaged'}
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
            {:else if entry.schemaVersion === 1 && entry.kind.startsWith('character.disclosure.') && entry.after?.field && Object.hasOwn(disclosureLabels, entry.after.field)}
              <p>{disclosureLabels[entry.after.field]}</p>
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
