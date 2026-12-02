<script lang="ts">
  import { onDestroy, tick, untrack } from 'svelte';
  import { campaignDate } from '../campaigns/api';
  import { latestRequest } from '../campaigns/view';
  import { readEntry, type CatalogDetail } from '../catalog/api';
  import EntryFacts from '../catalog/EntryFacts.svelte';
  import {
    builderError, readCatalogKinds, readSheet, referenceKey, type CatalogOption, type Sheet, type SheetReference,
  } from './api';
  import AdvancementBuilder from './AdvancementBuilder.svelte';
  import CharacterProfile from './CharacterProfile.svelte';
  import LifecycleControls from './LifecycleControls.svelte';
  import MigrationControls from './MigrationControls.svelte';
  import RulesSummary from './RulesSummary.svelte';
  import SheetState from './SheetState.svelte';
  import { draftModeLabel } from './draft-session';
  import './builder.css';

  let {campaignId, characterId, accountId, isDm, revision, onBack, onUpdate}: {
    campaignId: string;
    characterId: string;
    accountId: string;
    isDm: boolean;
    revision: number;
    onBack: () => void;
    onUpdate: () => void;
  } = $props();
  const uid = $props.id();
  const sheetRequests = latestRequest();
  const catalogRequests = latestRequest();
  const entryRequests = latestRequest();
  let sheet = $state<Sheet | null>(null);
  let catalog = $state<CatalogOption[]>([]);
  let entry = $state<CatalogDetail | null>(null);
  let selected = $state<SheetReference | null>(null);
  let selectedButton: HTMLButtonElement | null = null;
  let failure = $state('');
  let catalogFailure = $state('');
  let entryFailure = $state('');
  let heading = $state<HTMLHeadingElement>();
  let entryHeading = $state<HTMLHeadingElement>();
  let focused = false;
  const level = $derived(sheet?.state.level ?? sheet?.evaluation?.levels.length ?? sheet?.build.classes.length);
  const isOwner = $derived(!isDm && accountId === sheet?.accountId);
  const lifecycle = $derived(sheet?.lifecycle);
  const statusLabel = {active: 'Attivo', inactive: 'In preparazione', archived: 'Archiviato'};
  const historyLabel: Record<string, string> = {
    activated: 'Scheda attivata',
    'character.death.declare': 'Esito di morte registrato',
    'character.death.reverse': 'Esito di morte revocato',
    'character.death.finalize': 'Morte confermata, scheda archiviata',
    'character.advancement.unlock': 'Avanzamento sbloccato',
    'character.advancement.complete': 'Avanzamento completato',
    packMigrated: 'Riferimenti al Compendium aggiornati',
  };

  async function load() {
    const request = sheetRequests.begin();
    failure = '';
    // Historical details are only valid against the current authorized sheet projection.
    const open = selected;
    entryRequests.cancel();
    entry = null;
    try {
      const next = await readSheet(campaignId, characterId, request.signal);
      if (!request.current()) return;
      sheet = next;
      if (open && selected === open) {
        const pin = next.references.find(candidate => referenceKey(candidate) === referenceKey(open));
        if (pin) void openEntry(pin);
        else selected = null;
      }
    } catch (error) {
      if (!request.current()) return;
      sheet = null;
      selected = null;
      failure = builderError(error, 'La scheda non è disponibile.');
    }
  }

  async function loadCatalog() {
    const request = catalogRequests.begin();
    catalogFailure = '';
    try {
      const entries = await readCatalogKinds(campaignId, ['class'], request.signal);
      if (request.current()) catalog = entries;
    } catch (error) {
      if (!request.current()) return;
      catalog = [];
      catalogFailure = builderError(error, 'Le classi disponibili per l’avanzamento non sono state caricate.');
    }
  }

  $effect(() => {
    void revision;
    untrack(() => void load());
  });

  $effect(() => {
    void revision;
    if (isOwner && lifecycle?.advancement) untrack(() => void loadCatalog());
    return () => catalogRequests.cancel();
  });

  $effect(() => {
    if (heading && !focused) {
      focused = true;
      heading.focus();
    }
  });

  function updated() {
    onUpdate();
  }

  async function openEntry(pin: SheetReference, trigger?: HTMLButtonElement) {
    const request = entryRequests.begin();
    if (trigger) selectedButton = trigger;
    selected = pin;
    entry = null;
    entryFailure = '';
    if (trigger) {
      await tick();
      entryHeading?.focus();
    }
    try {
      const detail = await readEntry(campaignId, pin, undefined, request.signal);
      if (request.current()) entry = detail;
    } catch (error) {
      if (request.current()) entryFailure = builderError(error, 'La voce del Compendium non è disponibile.');
    }
  }

  async function closeEntry() {
    entryRequests.cancel();
    selected = null;
    entry = null;
    await tick();
    selectedButton?.focus();
    selectedButton = null;
  }

  function leave() {
    const body = document.getElementById(uid + '-sheet');
    if (body?.querySelector('[data-pwa-update-blocked]') && !window.confirm('Vuoi tornare all’elenco e scartare le modifiche non salvate?')) return;
    onBack();
  }

  onDestroy(() => {
    sheetRequests.cancel();
    catalogRequests.cancel();
    entryRequests.cancel();
  });
</script>

<section class="builder-workspace" id={uid + '-sheet'} aria-labelledby={uid + '-title'}>
  <button type="button" class="campaign-back" onclick={leave}><span aria-hidden="true">←</span> Tutti i personaggi</button>
  <header class="builder-header">
    <h3 id={uid + '-title'} tabindex="-1" bind:this={heading}>{sheet?.name ?? 'Scheda personaggio'}</h3>
    {#if sheet}
      <p class="campaign-muted">
        <span class:campaign-feedback={sheet.status === 'active'}>{statusLabel[sheet.status]}</span>
        {#if level} · Livello {level}{/if} · {draftModeLabel[sheet.mode]}
      </p>
    {/if}
  </header>
  {#if failure}
    <p class="campaign-problem" role="alert">{failure}</p>
    <div class="campaign-actions"><button type="button" onclick={load}>Riprova</button></div>
  {:else if !sheet}
    <p class="campaign-muted" role="status">Apertura scheda…</p>
  {:else}
    {#if lifecycle}
      <LifecycleControls {campaignId} {characterId} revision={sheet.revision} deathState={lifecycle.deathState}
        advancement={lifecycle.advancement} status={sheet.status} {isDm} {isOwner} canAdvance={(level ?? 1) < 20} onUpdate={updated} />
      {#if isOwner && lifecycle.advancement && sheet.status === 'active' && lifecycle.deathState === 'alive'}
        {#if catalogFailure}
          <p class="campaign-problem" role="alert">{catalogFailure}</p>
          <div class="campaign-actions"><button type="button" onclick={loadCatalog}>Ricarica le classi</button></div>
        {/if}
        <AdvancementBuilder {campaignId} {sheet} {catalog} {isOwner} onUpdate={updated} />
      {/if}
    {/if}
    <div class="builder-sheet-grid">
      {#if sheet.evaluation}
        <section class="builder-card" aria-label="Valori della scheda">
          <h4>Caratteristiche e calcoli</h4>
          <RulesSummary evaluation={sheet.evaluation} references={sheet.references} showIssues={false} />
        </section>
      {/if}
      <SheetState {campaignId} {sheet} {isDm} />
    </div>
    {#if sheet.build.profile}
      <CharacterProfile profile={sheet.build.profile} />
    {/if}
    {#if sheet.references.length}
      <section class="builder-card" aria-labelledby={uid + '-references'}>
        <h4 id={uid + '-references'}>Riferimenti al Compendium</h4>
        <ul class="campaign-records">
          {#each sheet.references as pin (referenceKey(pin))}
            <li class="campaign-record">
              <div class="campaign-record-line campaign-action-line">
                <div>
                  <strong>{pin.name ?? pin.entryId}</strong>
                  <p class="campaign-muted">{pin.sourceName ?? pin.packId} · {pin.packVersion} · Revisione {pin.revision}</p>
                </div>
                <button type="button" aria-label={`Consulta ${pin.name ?? pin.entryId}, revisione ${pin.revision}`}
                  aria-expanded={selected ? referenceKey(selected) === referenceKey(pin) : false}
                  onclick={(event) => openEntry(pin, event.currentTarget)}>Consulta</button>
              </div>
            </li>
          {/each}
        </ul>
        {#if selected}
          <section class="campaign-inline" aria-labelledby={uid + '-entry'}>
            <h4 id={uid + '-entry'} tabindex="-1" bind:this={entryHeading}>{entry?.name ?? selected.name ?? selected.entryId}</h4>
            {#if entryFailure}
              <p class="campaign-problem" role="alert">{entryFailure}</p>
            {:else if entry}
              <p class="campaign-muted">{entry.sourceName} · {entry.version} · Revisione {entry.revision}</p>
              <p class="builder-description reading-prose" lang={entry.language}>{entry.description}</p>
              <EntryFacts data={entry.data} language={entry.language} />
            {:else}
              <p class="campaign-muted" role="status">Caricamento della voce…</p>
            {/if}
            <div class="campaign-actions"><button type="button" onclick={closeEntry}>Chiudi voce</button></div>
          </section>
        {/if}
      </section>
    {/if}
    {#if isDm}
      <MigrationControls {campaignId} {characterId} revision={sheet.revision} references={sheet.references} {isDm} onUpdate={updated} />
    {/if}
    {#if sheet.history.length}
      <details class="builder-card builder-details">
        <summary>Storia della scheda</summary>
        <ol class="builder-detail-list">
          {#each sheet.history as event (event.revision)}
            <li>
              <strong>{historyLabel[event.action] ?? 'Scheda aggiornata'}</strong>
              <span class="campaign-muted"><time datetime={event.createdAt}>{campaignDate.format(new Date(event.createdAt))}</time> · Revisione {event.revision}</span>
            </li>
          {/each}
        </ol>
      </details>
    {/if}
  {/if}
</section>
