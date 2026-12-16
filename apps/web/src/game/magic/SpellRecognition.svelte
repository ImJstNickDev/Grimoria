<script lang="ts">
  import { referenceKey, type EntryRef } from '../../builder/api';
  import { readLanguage, searchCatalog, type CatalogItem } from '../../catalog/api';
  import { errorMessage } from '../../ui/api';
  import { newCommandId } from '../command';
  import { uncertainHitPointResult } from '../hp-api';
  import {
    openSpellRecognition, readDungeonMasterCasts, readSpellRecognition,
    type CastRecord, type RecognitionContext, type RecognitionOrigin, type RecognitionPhase,
  } from './api';
  import { castingTerms } from './presentation';

  let {campaignId, characterId, revision, onUpdate}: {
    campaignId: string; characterId: string; revision: number; onUpdate: () => void;
  } = $props();
  let context = $state<RecognitionContext>();
  let casts = $state<CastRecord[]>([]);
  let open = $state(false);
  let phase = $state<RecognitionPhase>('duringCasting');
  let origin = $state<'tracked' | 'table'>('tracked');
  let profile = $state('');
  let castId = $state('');
  let spellKey = $state('');
  let castingClassKey = $state('');
  let spellSearch = $state('');
  let classSearch = $state('');
  let spells = $state<CatalogItem[]>([]);
  let classes = $state<CatalogItem[]>([]);
  let level = $state<number | undefined>(0);
  let classSpell = $state(false);
  let anotherCaster = $state(false);
  let component = $state<'' | 'verbal' | 'somatic' | 'material'>('');
  let observed = $state(false);
  let tablePayment = $state(false);
  let busy = $state(false);
  let problem = $state('');
  let message = $state('');
  let reload = $state(0);

  const relevantCasts = $derived(casts.filter(cast => cast.characterId !== characterId &&
    (phase === 'duringCasting' ? ['announced', 'casting'].includes(cast.status) &&
      castingTerms(cast.preview.option.components ?? {}) :
      ['confirmed', 'resolved'].includes(cast.status))));
  const selectedCast = $derived(relevantCasts.find(cast => cast.id === castId));
  const spell = $derived(spells.map(reference).find(entry => referenceKey(entry) === spellKey));
  const castingClass = $derived(classes.map(reference).find(entry => referenceKey(entry) === castingClassKey));
  const action = $derived(context?.sources.length === 1 ? context.sources[0].reference :
    context?.sources.find(source => referenceKey(source.reference) === profile)?.reference);
  const available = $derived(context?.sessionId && action && observed && (context.recordedCombat
    ? context.encounter : tablePayment) && (origin === 'tracked' ? selectedCast :
      spell && level !== undefined && Number.isInteger(level) && level >= 0 && level <= 9 && anotherCaster &&
      (!classSpell || castingClass) && (phase === 'afterEffect' || component)));

  $effect(() => {
    const campaign = campaignId;
    const character = characterId;
    void revision;
    void reload;
    const controller = new AbortController();
    void readSpellRecognition(campaign, character, controller.signal).then(result => {
      if (!controller.signal.aborted) context = result;
    }).catch(cause => {
      if (!controller.signal.aborted && open) problem = errorMessage(cause, 'Identificazione non disponibile.');
    });
    return () => controller.abort();
  });

  $effect(() => {
    if (!open || origin !== 'tracked') return;
    const campaign = campaignId;
    void revision;
    void reload;
    const controller = new AbortController();
    void readDungeonMasterCasts(campaign, controller.signal).then(result => {
      if (!controller.signal.aborted) casts = result.casts;
    }).catch(cause => {
      if (!controller.signal.aborted) problem = errorMessage(cause, 'Lanci registrati non disponibili.');
    });
    return () => controller.abort();
  });

  $effect(() => {
    if (!open || origin !== 'table') return;
    const controller = new AbortController();
    const campaign = campaignId;
    const spellQuery = spellSearch;
    const classQuery = classSearch;
    const includeClasses = classSpell;
    void readLanguage(campaign, controller.signal).then(async ({language}) => {
      const filters = {source: '', offset: 0};
      const [spellResults, classResults] = await Promise.all([
        searchCatalog(campaign, {...filters, kind: 'spell', q: spellQuery}, language, controller.signal),
        includeClasses ? searchCatalog(campaign, {...filters, kind: 'class', q: classQuery}, language, controller.signal) : null,
      ]);
      if (!controller.signal.aborted) {
        spells = spellResults.items;
        classes = classResults?.items ?? [];
      }
    }).catch(cause => {
      if (!controller.signal.aborted) problem = errorMessage(cause, 'Ricerca nel Compendium non disponibile.');
    });
    return () => controller.abort();
  });

  function reference(entry: CatalogItem): EntryRef {
    return {entryId: entry.id, packId: entry.packId, packVersion: entry.version, revision: entry.revision};
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!context?.sessionId || !action || !available || busy) return;
    let source: RecognitionOrigin;
    if (origin === 'tracked' && selectedCast) {
      source = {kind: 'tracked', castId: selectedCast.id, revision: selectedCast.intentRevision};
    } else if (origin === 'table' && spell && level !== undefined) {
      source = {kind: 'table', spell, level, castingClass: classSpell ? castingClass ?? null : null,
        otherCaster: anotherCaster, perceivedComponent: phase === 'duringCasting' ? component || null : null};
    } else return;
    busy = true;
    problem = '';
    message = '';
    const snapshot = context;
    const campaign = campaignId;
    const character = characterId;
    const rule = action;
    const commandId = newCommandId();
    const timing = phase;
    const payment = tablePayment;
    const send = () => openSpellRecognition(campaign, character, snapshot, rule, timing, source, payment, commandId);
    try {
      try { await send(); } catch (cause) {
        if (!uncertainHitPointResult(cause)) throw cause;
        await send();
      }
      message = 'Prova di Arcana inviata in privato.';
      observed = false;
      tablePayment = false;
      onUpdate();
    } catch (cause) {
      problem = errorMessage(cause, 'La prova non è stata inviata.');
    } finally {
      busy = false;
      reload++;
    }
  }
</script>

{#if context?.sources.length}
  <details bind:open>
    <summary>Identifica un incantesimo</summary>
    {#if context.sessionId}
      <form class="recognition-fields" onsubmit={submit}>
        {#if context.sources.length > 1}
          <label>Fonte della regola
            <select bind:value={profile} required>
              <option value="">Scegli una fonte</option>
              {#each context.sources as source (referenceKey(source.reference))}
                <option value={referenceKey(source.reference)}>{source.name}</option>
              {/each}
            </select>
          </label>
        {/if}
        <label>Finestra
          <select bind:value={phase} onchange={() => { observed = false; tablePayment = false; castId = ''; }}>
            <option value="duringCasting">Durante il lancio · Reazione</option>
            <option value="afterEffect">Dopo aver percepito l’effetto · Azione</option>
          </select>
        </label>
        <label>Origine
          <select bind:value={origin} onchange={() => { observed = false; }}>
            <option value="tracked">Lancio registrato</option>
            <option value="table">Lancio dichiarato al tavolo</option>
          </select>
        </label>
        {#if origin === 'tracked'}
          <label>Lancio osservato
            <select bind:value={castId} onchange={() => { observed = false; }} required>
              <option value="">Scegli un lancio</option>
              {#each relevantCasts as cast (cast.id)}
                <option value={cast.id}>{cast.preview.option.spellName} · {cast.characterName}</option>
              {/each}
            </select>
          </label>
        {:else}
          <label>Cerca nel Compendium <input type="search" bind:value={spellSearch} oninput={() => { spellKey = ''; observed = false; }} /></label>
          <label>Incantesimo
            <select bind:value={spellKey} onchange={() => { observed = false; }} required>
              <option value="">Scegli un incantesimo</option>
              {#each spells as entry (entry.releaseId + ':' + entry.id)}
                <option value={referenceKey(reference(entry))}>{entry.name} · {entry.sourceName}</option>
              {/each}
            </select>
          </label>
          <label>Livello effettivo <input type="number" min="0" max="9" bind:value={level} required /></label>
          <label><input type="checkbox" bind:checked={anotherCaster} required /> Il lancio è di un altro soggetto</label>
          {#if phase === 'duringCasting'}
            <label>Componente percepita
              <select bind:value={component} required>
                <option value="">Scegli una componente</option>
                <option value="verbal">Verbale</option>
                <option value="somatic">Somatica</option>
                <option value="material">Materiale</option>
              </select>
            </label>
          {/if}
          <label><input type="checkbox" bind:checked={classSpell} /> È stato lanciato come incantesimo di classe</label>
          {#if classSpell}
            <label>Cerca classe <input type="search" bind:value={classSearch} oninput={() => { castingClassKey = ''; }} /></label>
            <label>Classe di lancio
              <select bind:value={castingClassKey} required>
                <option value="">Scegli la classe</option>
                {#each classes as entry (entry.releaseId + ':' + entry.id)}
                  <option value={referenceKey(reference(entry))}>{entry.name} · {entry.sourceName}</option>
                {/each}
              </select>
            </label>
          {/if}
        {/if}
        <label><input type="checkbox" bind:checked={observed} required />
          {phase === 'duringCasting' ? 'Il personaggio percepisce il lancio in corso' : 'Il personaggio ha percepito l’effetto del lancio'}
        </label>
        {#if !context.recordedCombat}
          <label><input type="checkbox" bind:checked={tablePayment} required />
            {phase === 'duringCasting' ? 'La reazione è disponibile al tavolo' : 'È il turno del personaggio e l’azione è disponibile al tavolo'}
          </label>
        {/if}
        <button type="submit" class="shell-button shell-primary" disabled={busy || !available}>Richiedi la prova di Arcana</button>
      </form>
    {/if}
    {#if problem}<p class="campaign-problem" role="alert">{problem}</p>{/if}
    {#if message}<p role="status">{message}</p>{/if}
  </details>
{/if}

<style>
  summary { cursor: pointer; }
  .recognition-fields { display: grid; gap: var(--space-3); margin-block: var(--space-3); }
  .recognition-fields label { display: grid; gap: var(--space-1); }
  .recognition-fields label:has(input[type='checkbox']) { display: flex; align-items: baseline; }
  .recognition-fields button { justify-self: start; }
</style>
