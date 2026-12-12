<script lang="ts">
  import InventoryPage from './inventory/InventoryPage.svelte';
  import Star from '@lucide/svelte/icons/star';
  import { onDestroy, tick } from 'svelte';
  import { builderError, referenceKey, type Sheet } from '../builder/api';
  import Backstory from '../builder/Backstory.svelte';
  import MigrationControls from '../builder/MigrationControls.svelte';
  import OperationalGrantControls from '../builder/OperationalGrantControls.svelte';
  import { formatProfileDetail, profileDetails, profileLocale, profileNotes } from '../builder/profile';
  import { saveTranscribedDefinition } from '../builder/transcription';
  import type { People } from '../campaigns/api';
  import { latestRequest } from '../campaigns/view';
  import { readEntry, type CatalogDetail } from '../catalog/api';
  import EntryFacts from '../catalog/EntryFacts.svelte';
  import Icon from '../ui/Icon.svelte';
  import { ApiError } from '../ui/api';
  import CharacterIllustration from './CharacterIllustration.svelte';
  import CharacterDisclosures from './CharacterDisclosures.svelte';
  import CharacterProfileEditor from './CharacterProfileEditor.svelte';
  import Balances from './rest/Balances.svelte';
  import ChoiceForm from './rest/ChoiceForm.svelte';
  import type { CharacterRests } from './rest/model';
  import type { RuntimeActivation, RuntimeBonusRecovery, RuntimeConversion, RuntimeOperation, RuntimeResource, RuntimeRest, RuntimeView } from './runtime-api';
  import { conversionAmounts, conversionCadence, conversionKey, declaredConversionRequest, needsConversionAttestation } from './runtime/conversions';
  import TransformationAbility from './runtime/TransformationAbility.svelte';
  import CompanionDialog from './runtime/CompanionDialog.svelte';
  import CastLedger from './magic/CastLedger.svelte';
  import SentientCasts from './magic/SentientCasts.svelte';
  import OpenSpellReaction from './magic/OpenSpellReaction.svelte';
  import SpellFacts from './magic/SpellFacts.svelte';
  import SpellRecognition from './magic/SpellRecognition.svelte';
  import ReactionReview from './magic/ReactionReview.svelte';
  import { readMagicSheet, type CastRecord, type MagicSheet, type SpellReactionTrigger } from './magic/api';
  import { reactionTriggers } from './magic/presentation';
  import FavoriteToggle from './runtime/FavoriteToggle.svelte';
  import PoolCounter from './runtime/PoolCounter.svelte';
  import Resources from './runtime/Resources.svelte';
  import {
    equipmentFor, hitDie, isSlot, levelLabel, pageEntry, referenceIndex, resourceName, resourcesFor, restNames, sourceName,
    spellsFor, type PageEntry, type RuntimePage, type SpellEntry,
  } from './runtime/pages-model';

  let {
    page, campaignId, characterId, revision, sheet, portrait, people, isDm, isOwner, runtime, onCommand,
    illustrationShortcut = 0, rest = null, onRest, restView, onUpdate,
  }: {
    page: RuntimePage;
    campaignId: string;
    characterId: string;
    revision: number;
    sheet: Sheet;
    portrait?: string | null;
    illustrationShortcut?: number;
    people: People;
    isDm: boolean;
    isOwner: boolean;
    runtime: RuntimeView | null;
    onCommand: (operation: RuntimeOperation) => Promise<void>;
    rest?: RuntimeRest | null;
    onRest: (rest: RuntimeRest) => void;
    restView: CharacterRests | null;
    onUpdate: (clear?: boolean) => void;
  } = $props();

  const uid = $props.id();
  const locale = profileLocale();
  const coins = [['pp', 'Platino'], ['gp', 'Oro'], ['ep', 'Electrum'], ['sp', 'Argento'], ['cp', 'Rame']] as const;
  const references = $derived(referenceIndex(sheet));
  const coinState = $derived(sheet.state.coins);
  const resources: RuntimeResource[] = $derived(runtime?.resources ?? (sheet.state.resources ?? []).map(resource => ({
    ...resource, name: resource.name ?? resource.key ?? 'Risorsa',
  })));
  const eligible = $derived(runtime?.eligibleFavorites ?? []);
  const favoriteIds = $derived(new Set(runtime?.favorites.map(favorite => favorite.id)));
  const canFavorite = $derived(Boolean(runtime?.capabilities.setFavorite));
  const resourceView = $derived(resourcesFor(sheet, resources, eligible));
  const activations = $derived(new Map((runtime?.activations ?? []).map(row => [referenceKey(row.reference), row])));
  let magicBundle = $state.raw<{scope:string; view:MagicSheet} | null>(null);
  const magicScope = $derived(`${campaignId}/${characterId}`);
  const magic = $derived(magicBundle?.scope === magicScope && (isDm || isOwner) ? magicBundle.view : null);
  let magicLoad = $state(0);
  let magicSearch = $state('');
  let magicRank = $state('');
  let magicAvailability = $state('');
  let magicSource = $state('');
  let magicLedgerOpen = $state(false);
  let magicArchive = $state<CastRecord | undefined>();
  let casting = $state(false);
  let castingBusy = $state(false);
  let castTrigger = $state<HTMLButtonElement>();
  const knownSpells = $derived(spellsFor(sheet, eligible, runtime?.preparedSpells));
  const spellOptions = $derived([...knownSpells, ...(magic?.additionalSpells ?? []).flatMap(row => {
    if (knownSpells.some(spell => spell.id === referenceKey(row.spell))) return [];
    return [{
      ...pageEntry({...row.spell, releaseId: row.releaseId, name: row.name, kind: 'spell', spellLevel: row.level, sourceName: row.sourceName}),
      level: row.level, pact: false, ordinary: true, canUseSlot: false,
    }];
  })].sort((a, b) => a.name.localeCompare(b.name, 'it')));
  const magicSources = $derived([...new Set(spellOptions.map(spell => spell.source).filter(Boolean))].sort());
  const spells = $derived(spellOptions.filter(spell =>
    (!magicSearch || (spell.name + ' ' + (spell.source ?? '')).normalize('NFD').replace(/\p{Diacritic}/gu, '').toLowerCase()
      .includes(magicSearch.trim().normalize('NFD').replace(/\p{Diacritic}/gu, '').toLowerCase()))
    && (!magicRank || spell.level === Number(magicRank))
    && (!magicSource || spell.source === magicSource)
    && (!magicAvailability || (magicAvailability === 'ready') === spell.canUseSlot)));
  const magicFiltered = $derived(Boolean(magicSearch || magicRank || magicAvailability || magicSource));
  const ordinarySlots = $derived(resources.filter(item => item.kind === 'spellSlot'));
  const pactSlots = $derived(resources.filter(item => item.kind === 'pactSlot'));
  const ordinaryLevels = $derived([...new Set([
    ...ordinarySlots.flatMap(resource => resource.slotLevel == null ? [] : [resource.slotLevel]),
    ...spells.flatMap(spell => spell.ordinary && spell.level != null && spell.level > 0 ? [spell.level] : []),
  ])].sort((a, b) => a - b));
  const pactSpells = $derived(spells.filter(spell => spell.pact && spell.level != null && spell.level > 0));
  const equipment = $derived(equipmentFor(sheet, eligible));
  const weapons = $derived(equipment.filter(entry => entry.pin?.kind === 'weapon'));
  const gear = $derived(equipment.filter(entry => entry.pin?.kind !== 'weapon'));
  const spellcasting = $derived(sheet.spellcasting ?? []);
  const profile = $derived(sheet.build.profile);
  const notes = $derived(profileNotes.filter(({key}) => profile?.[key]?.trim()));
  const identity = $derived(profileDetails.flatMap(({key, label}) => {
    const value = formatProfileDetail(profile?.[key], locale).trim();
    return value ? [{label, value}] : [];
  }));
  const originPins = $derived(sheet.references.filter(pin =>
    ['class', 'subclass', 'species', 'lineage', 'background'].includes(pin.kind ?? '')));
  const classSummary = $derived(sheet.evaluation?.classLevels.map(row => {
    const name = sourceName(row.class, references);
    return name ? `${name} ${row.level}` : null;
  }).filter(Boolean).join(' · '));
  const level = $derived(sheet.state.level ?? sheet.evaluation?.levels.length);
  let localRest = $state<RuntimeRest>('short');
  let recoveryHeading = $state<HTMLHeadingElement>();
  let restSection = $state<HTMLElement>();
  let selected = $state<{entry: PageEntry; resourceId?: string} | null>(null);
  const selectedResource = $derived(resources.find(resource => resource.id === selected?.resourceId));
  const selectedActivation = $derived(selected && activations.get(selected.entry.id));
  const activationCost = $derived(resources.find(resource => resource.id === selectedActivation?.cost?.resourceId));
  let confirmBonusAction = $state(false);
  let confirmRequirements = $state(false);
  const activationStatistics: Record<RuntimeActivation['contributions'][number]['stat'], string> = {
    'armor.class': 'Classe Armatura',
    'movement.walk': 'Velocità sul terreno',
    'movement.all': 'Velocità',
    'check.acrobatics': 'Prove di Acrobazia',
    'save.concentration': 'Tiri salvezza per mantenere la Concentrazione',
  };
  const blockedActivation: Record<NonNullable<RuntimeActivation['blockedReason']>, string> = {
    permission: 'La policy della campagna limita l’uso della risorsa.',
    requirements: 'I requisiti della capacità non sono soddisfatti.',
    missingStatistic: 'Manca un valore della scheda richiesto dalla capacità.',
    resource: 'La riserva richiesta non è disponibile.',
    combatTurn: 'Serve un’azione bonus disponibile durante il tuo turno.',
  };
  let detail = $state<CatalogDetail | null>(null);
  let detailError = $state('');
  let commandError = $state('');
  let writing = $state(false);
  let savedDefinition = $state('');
  let selectedConversion = $state<RuntimeConversion | null>(null);
  let selectedBonusRecovery = $state<RuntimeBonusRecovery | null>(null);
  const recoveryBlocked: Record<NonNullable<RuntimeBonusRecovery['blockedReason']>, string> = {
    expended: 'Disponibile dopo un riposo breve o lungo.',
    full: 'Riserva al massimo.',
    permission: 'La policy della campagna limita l’uso della capacità.',
    requirements: 'Il personaggio non può usare un’azione bonus.',
    combatTurn: 'Serve un’azione bonus disponibile durante il tuo turno.',
  };
  let correctionCurrent = $state<number | undefined>();
  let correctionMaximum = $state<number | undefined>();
  const conversions = $derived((runtime?.conversions ?? []).flatMap(operation => {
    const from = resources.find(pool => pool.id === operation.fromResourceId);
    const to = resources.find(pool => pool.id === operation.toResourceId);
    return from && to ? [{operation, from, to}] : [];
  }));
  const details = latestRequest();
  let definitionRequest: AbortController | null = null;

  $effect(() => {
    if (page === 'profile' && rest && recoveryHeading) {
      localRest = rest;
      recoveryHeading.focus({preventScroll: true});
      restSection?.scrollIntoView({block: 'nearest', behavior: 'instant'});
    }
  });

  $effect(() => {
    const current = selected;
    if (current?.entry.pin && !references.has(referenceKey(current.entry.pin))
      && !magic?.additionalSpells?.some(row => referenceKey(row.spell) === current.entry.id)) closeDetail();
  });

  $effect(() => {
    if (page !== 'magic' || sheet.status !== 'active' || (!isDm && !isOwner)) return;
    const campaign = campaignId;
    const character = characterId;
    const scope = magicScope;
    const controller = new AbortController();
    void revision; void magicLoad;
    void readMagicSheet(campaign, character, controller.signal).then(result => {
      if (!controller.signal.aborted) {
        magicBundle = {scope, view:result};
        const refresh = magicArchive && result.casts.find(cast => cast.id === magicArchive?.id);
        if (refresh) magicArchive = refresh;
      }
    }).catch(error => {
      if (!controller.signal.aborted && error instanceof ApiError && [401, 403, 404].includes(error.status)) {
        magicBundle = null;
        magicArchive = undefined;
      }
    });
    return () => controller.abort();
  });

  function spellReaction(data: Record<string, unknown> | undefined): {
    triggers: SpellReactionTrigger[]; requiresObservableComponent: boolean;
  } {
    const definition = data?.castReaction;
    if (!definition || typeof definition !== 'object' || !('on' in definition) || !Array.isArray(definition.on)) {
      return {triggers:[], requiresObservableComponent:false};
    }
    return {
      triggers: definition.on.filter((event): event is SpellReactionTrigger => typeof event === 'string' && Object.hasOwn(reactionTriggers, event)),
      requiresObservableComponent: 'requiresObservableComponent' in definition && definition.requiresObservableComponent === true,
    };
  }

  function openCastRecord(record: CastRecord) {
    magicArchive = record;
    casting = true;
  }

  function closeCast() {
    const restore = casting && Boolean(selected);
    magicArchive = undefined;
    casting = false;
    if (restore) void tick().then(() => castTrigger?.focus({preventScroll:true}));
  }

  function castChanged() {
    magicLoad += 1;
    onUpdate();
  }

  function validCorrection(current: number | undefined, maximum: number | undefined) {
    return current !== undefined && maximum !== undefined && Number.isInteger(current) && Number.isInteger(maximum)
      && current >= 0 && current <= maximum && maximum <= 4_294_967_295;
  }

  function signed(value: number) {
    return value < 0 ? `−${-value}` : `+${value}`;
  }

  async function loadDetail(pin: NonNullable<PageEntry['pin']>) {
    const request = details.begin();
    detail = null;
    detailError = '';
    try {
      const result = await readEntry(campaignId, pin, undefined, request.signal);
      if (!request.current()) return;
      if (result.id !== pin.entryId || result.releaseId !== pin.releaseId || result.revision !== pin.revision
        || result.packId !== pin.packId || result.version !== pin.packVersion) {
        detailError = 'La revisione fissata sulla scheda non è disponibile.';
        return;
      }
      detail = result;
    } catch (error) {
      if (request.current()) detailError = builderError(error, 'La voce del Compendium non è disponibile.');
    }
  }

  function openDetail(entry: PageEntry, opener: HTMLButtonElement, resource?: RuntimeResource) {
    opener.focus({preventScroll: true});
    commandError = '';
    confirmBonusAction = false;
    confirmRequirements = false;
    savedDefinition = '';
    correctionCurrent = resource?.current;
    correctionMaximum = resource?.maximum;
    detailError = '';
    detail = null;
    selected = {entry, resourceId: resource?.id};
    if (entry.pin) void loadDetail(entry.pin);
  }

  function closeDetail() {
    closeCast();
    details.cancel();
    selected = null;
    selectedConversion = null;
    selectedBonusRecovery = null;
    detail = null;
  }

  async function command(operation: RuntimeOperation, dismiss = false) {
    if (writing) return;
    writing = true;
    commandError = '';
    try {
      await onCommand(operation);
      if (dismiss) closeDetail();
    } catch (error) {
      commandError = builderError(error, 'Impossibile completare l’operazione.');
    } finally {
      writing = false;
    }
  }

  function convert(operation: RuntimeConversion, from: RuntimeResource, to: RuntimeResource, opener: HTMLButtonElement) {
    if (operation.id !== 'wildShapeToSlot') {
      const {spend, grant} = conversionAmounts(operation);
      const cadence = conversionCadence(operation);
      openDetail({
        id: from.id, name: operation.id === 'declared' ? 'Converti risorse' : 'Converti lo slot', icon: 'spell-slot',
        summary: `Consuma ${spend} di ${resourceName(from)} per ottenere ${grant} di ${resourceName(to)}.${cadence ? ` ${cadence}.` : ''}`,
      }, opener);
      selectedConversion = operation;
    } else {
      void command({kind: 'convert', conversionId: operation.id, fromResourceId: from.id});
    }
  }

  function submitConversion(conversion: RuntimeConversion) {
    if (conversion.id === 'declared') {
      return command({kind:'convertResources', conversion:declaredConversionRequest(conversion,true)},true);
    }
    return command({kind:'convert', conversionId:conversion.id, fromResourceId:conversion.fromResourceId,
      confirmTurn:needsConversionAttestation(conversion) ? true : undefined, expectedTurn:conversion.expectedTurn,
      source:conversion.id === 'slotToResource' ? conversion.source : undefined},true);
  }

  function recoverWithAbility(recovery: RuntimeBonusRecovery, opener: HTMLButtonElement) {
    const pool = resources.find(resource => resource.id === recovery.resourceId);
    if (!pool) return;
    openDetail({
      id: pool.id, name: recovery.name, icon: 'spell-slot',
      summary: `Usa l’azione bonus per recuperare un uso di ${resourceName(pool)}.`,
    }, opener);
    selectedBonusRecovery = recovery;
  }

  function favoriteClick(entry: PageEntry, opener: HTMLButtonElement) {
    if (!entry.favorite || !canFavorite) return;
    if (favoriteIds.has(entry.favorite.id)) openDetail(entry, opener);
    else void command({kind: 'setFavorite', favoriteId: entry.favorite.id, selected: true});
  }

  function openResource(resource: RuntimeResource, opener: HTMLButtonElement) {
    const pin = resource.reference ? references.get(referenceKey(resource.reference)) : undefined;
    const entry = pin ? {...pageEntry(pin), name: resourceName(resource)} : {
      id: resource.id, name: resourceName(resource), icon: 'spell-slot' as const,
    };
    openDetail(hitDie(resource) ? {...entry, summary: 'Registra il consumo del dado e la cura separatamente. Il dado si tira al tavolo.'} : entry,
      opener, resource);
  }

  function itemCharge(entry: PageEntry) {
    return entry.item ? resources.find(resource => resource.key === `item-charge.${entry.item?.id}`) : undefined;
  }

  async function saveDefinition(entry: PageEntry) {
    if (writing || !entry.item || entry.item.reference || !isDm) return;
    const request = new AbortController();
    definitionRequest = request;
    writing = true;
    commandError = '';
    try {
      const result = await saveTranscribedDefinition(campaignId, characterId, entry.item.id, request.signal);
      if (!request.signal.aborted) savedDefinition = result.created
        ? 'Definizione salvata. Puoi attivare il manuale che la contiene dal Compendium.'
        : 'Questa definizione è già disponibile nel Compendium.';
    } catch (error) {
      if (!request.signal.aborted) commandError = builderError(error, 'Impossibile salvare la definizione.');
    } finally {
      if (!request.signal.aborted) writing = false;
    }
  }

  onDestroy(() => {
    details.cancel();
    definitionRequest?.abort();
  });
</script>

{#snippet levelHeading(pool: RuntimeResource, label: string)}
  <h3 class="level-bar">
    <button type="button" class="slot-counter" aria-haspopup="dialog"
      aria-label={`Gestisci ${label}, ${pool.current} di ${pool.maximum} disponibili`}
      onclick={event => openResource(pool, event.currentTarget)}>
      <span>{label}</span>
      <PoolCounter pool={{max: pool.maximum}} current={pool.current} icon={pool.kind === 'pactSlot' ? 'spell-slot' : 'slot-diamond'} />
    </button>
  </h3>
{/snippet}

{#snippet spellList(entries: SpellEntry[])}
  {#if entries.length}
    <ul class="lookup-list">
      {#each entries as spell (spell.id)}
        {@const favorite = spell.favorite}
        <li class="lookup-row">
          <button type="button" class="lookup" aria-haspopup="dialog"
            onclick={event => openDetail(spell, event.currentTarget)}>
            <span class="lookup-icon"><Icon name={spell.icon} size={19} /></span>
            <span class="lookup-main"><span class="lookup-name">{spell.name}</span>{#if spell.source}<small>{spell.source}</small>{/if}</span>
            {#if spell.summary}<span class="lookup-note">{spell.summary}</span>{/if}
            {#if !favorite || !canFavorite}<Icon name="chevron-right" size={15} />{/if}
          </button>
          {#if favorite && canFavorite}
            <FavoriteToggle opensDetail name={spell.name} active={favoriteIds.has(favorite.id)}
              ontoggle={opener => favoriteClick(spell, opener)} />
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
{/snippet}

{#snippet recovery()}
  <section class="recovery" aria-labelledby={uid + '-rest'} bind:this={restSection}>
    <div class="section-top rest-top">
      <div>
        <h2 id={uid + '-rest'} bind:this={recoveryHeading} tabindex="-1">{restNames[localRest]}</h2>
        <p>Recuperi di {sheet.name}</p>
      </div>
      <div class="segments" aria-label="Tipo di riposo">
        <button type="button" aria-pressed={localRest === 'short'} onclick={() => localRest = 'short'}>
          <Icon name="rest-short" size={16} /> Breve
        </button>
        <button type="button" aria-pressed={localRest === 'long'} onclick={() => localRest = 'long'}>
          <Icon name="rest-long" size={16} /> Lungo
        </button>
      </div>
    </div>
    {#if restView}
      <div class="rest-layout">
        <section class="rest-ledger"><h3>Recuperi previsti</h3>
          {#if runtime?.temporaryProficiencies?.length}
            <p><strong>Competenze fino al prossimo riposo lungo</strong></p>
            <ul class="runtime-list">
              {#each runtime.temporaryProficiencies as proficiency (referenceKey(proficiency.reference))}
                <li>{proficiency.name}</li>
              {/each}
            </ul>
          {/if}
          <Balances changes={restView[localRest].changes} {resources} />
          {#each resources as pool (pool.id)}
            {@const recovery = pool.recoveries?.find(item => item.rest === localRest)}
            {#if recovery}
              <p>{resourceName(pool)} · {recovery.kind === 'full' ? 'Recupero completo' : '+' + recovery.amount}
                {#each pool.sources ?? [] as ref}<small> · {sourceName(ref, references) ?? ref.entryId}</small>{/each}</p>
            {/if}
          {/each}
        </section>
        <section class="rest-options"><h3>Scelte facoltative</h3>
          {#each restView[localRest].choices as choice}
            <ChoiceForm {choice} {resources} sourceLabel={ref => sourceName(ref, references) ?? ref.entryId} />
          {:else}<p class="support">Nessuna scelta facoltativa disponibile.</p>{/each}
        </section>
      </div>
      {#each restView.attestations[localRest] as text}<p class="support">{text}</p>{/each}
      {#each restView.requirements[localRest] as rule}<p class="support">{rule.message}</p>{/each}
    {:else}<p class="support">Anteprima del riposo non disponibile.</p>{/if}
    <p class="rest-authority"><Icon name="info" size={16} />Il Dungeon Master dichiara il riposo.</p>
  </section>
{/snippet}

{#if page === 'resources'}
  <Resources tracked={resourceView.tracked} groups={resourceView.groups} {activations} {favoriteIds} {canFavorite}
    oninspect={openDetail} onrest={onRest} ontogglefavorite={favoriteClick} />
  {#each runtime?.transformations ?? [] as ability (referenceKey(ability.reference))}
    <TransformationAbility {ability} {campaignId} {characterId} {isDm} {writing}
      canActivate={runtime?.capabilities.activateAbility ?? false}
      canEnd={runtime?.capabilities.endAbility ?? false} oncommand={command} />
  {/each}
  {#if runtime?.portent?.length}
    <section class="rest-options"><h3>Portento</h3><p>Risultati registrati · {runtime.portent.join(' · ')}</p></section>
  {/if}
  {#each runtime?.d20Substitutions ?? [] as pool (referenceKey(pool.source))}
    <section class="rest-options"><h3>{pool.name}</h3>
      <p>{pool.results.length ? 'Risultati registrati · ' + pool.results.join(' · ') : 'Tutti i risultati sono stati usati.'}</p>
    </section>
  {/each}
  {#if conversions.length || runtime?.canResetConversion}
    <section class="rest-options"><h3>Conversioni</h3>
      {#each conversions as {operation, from, to} (conversionKey(operation))}
        <p>{resourceName(from)} → {resourceName(to)}</p>
        {#if runtime?.capabilities.convert}
          <button type="button" class="shell-button" disabled={writing}
            onclick={event => convert(operation, from, to, event.currentTarget)}>
            {operation.id === 'declared' ? 'Converti risorse' : operation.id === 'wildShapeToSlot' ? 'Converti un uso' : 'Converti lo slot'}
          </button>
        {/if}
      {/each}
      {#if runtime?.canResetConversion}
        <button type="button" class="shell-button" disabled={writing}
          onclick={() => command({kind: 'resetConversion'})}>Ripristina l’uso della conversione</button>
      {/if}
    </section>
  {/if}
  {#if runtime?.bonusRecoveries?.length}
    <section class="rest-options"><h3>Recupero con azione bonus</h3>
      {#each runtime.bonusRecoveries as recovery (referenceKey(recovery.source))}
        <p>{recovery.name}</p>
        {#if recovery.blockedReason}
          <p>{recoveryBlocked[recovery.blockedReason]}</p>
        {:else}
          <button type="button" class="shell-button" disabled={writing}
            onclick={event => recoverWithAbility(recovery, event.currentTarget)}>Recupera un uso</button>
        {/if}
        {#if recovery.canRearm}
          <button type="button" class="shell-button" disabled={writing}
            onclick={() => command({kind:'rearmRecovery', source: recovery.source})}>Ripristina l’uso della capacità</button>
        {/if}
      {/each}
    </section>
  {/if}
{:else if page === 'magic'}
  <section class="sheet-domain magic-domain" aria-labelledby={uid + '-magic'}>
    <div class="chapter-opening"><h2 class="chapter-title" id={uid + '-magic'}>Magia</h2></div>
    {#if spellcasting.length}
      <div class="casting-sources" aria-label="Statistiche di lancio">
        {#each spellcasting as source (referenceKey(source.reference))}
          <section class="casting-source" aria-label={`Statistiche di lancio · ${source.name}`}>
            <div class="casting-heading"><Icon name="spell-slot" size={21} /><h3>{source.name}</h3></div>
            <dl class="metrics casting-metrics">
              <div><dt>Caratteristica</dt><dd>{source.abilityName}</dd></div>
              <div><dt>CD incantesimi</dt><dd>{source.saveDc ?? '—'}</dd></div>
              <div><dt>Attacco</dt><dd>{source.attackBonus == null ? '—' : signed(source.attackBonus)}</dd></div>
            </dl>
          </section>
        {/each}
      </div>
    {/if}
    {#if spellOptions.length || magic?.casts.length}
      <div class="magic-tools">
        {#if spellOptions.length}
          <details class="spell-filters" open={magicFiltered || undefined}>
            <summary>Cerca e filtra{#if magicFiltered}<span> · {spells.length} {spells.length === 1 ? 'incantesimo' : 'incantesimi'}</span>{/if}</summary>
            <div class="spell-filter-fields">
              <label>Cerca per nome o fonte <input type="search" bind:value={magicSearch} /></label>
              <label>Livello
                <select bind:value={magicRank}>
                  <option value="">Tutti</option>
                  <option value="0">Trucchetti</option>
                  {#each [...new Set(spellOptions.flatMap(spell => spell.level ? [spell.level] : []))].sort((a, b) => a - b) as rank (rank)}
                    <option value={String(rank)}>{rank}° livello</option>
                  {/each}
                </select>
              </label>
              {#if magicSources.length > 1}
                <label>Fonte
                  <select bind:value={magicSource}>
                    <option value="">Tutte</option>
                    {#each magicSources as name (name)}<option value={name}>{name}</option>{/each}
                  </select>
                </label>
              {/if}
              <label>Preparazione
                <select bind:value={magicAvailability}>
                  <option value="">Tutti</option>
                  <option value="ready">Pronti per slot</option>
                  <option value="unready">Altre modalità o da preparare</option>
                </select>
              </label>
              {#if magicFiltered}
                <button type="button" class="shell-button shell-plain" onclick={() => {
                  magicSearch = ''; magicRank = ''; magicSource = ''; magicAvailability = '';
                }}>Azzera</button>
              {/if}
            </div>
          </details>
        {/if}
        <CastLedger casts={magic?.casts ?? []} bind:open={magicLedgerOpen} onChoose={openCastRecord} />
        {#if isDm && runtime}
          <ReactionReview {campaignId} {characterId} reactions={magic?.reactions ?? []} context={runtime} onUpdate={castChanged} />
          {#key magicScope}<SpellRecognition {campaignId} {characterId} revision={revision + magicLoad} onUpdate={castChanged} />{/key}
        {/if}
      </div>
    {/if}
    {#if isDm || isOwner}
      {#key magicScope}<SentientCasts {campaignId} {characterId} {isDm} revision={revision + magicLoad} onUpdate={castChanged} />{/key}
    {/if}
    {#if !spells.length && magicFiltered}
      <p class="support">Nessun incantesimo corrisponde ai filtri selezionati.</p>
    {/if}
    {#if spells.length || (!magicFiltered && (ordinarySlots.length || pactSlots.length))}
      <div class="spellbook">
        {#if spells.some(spell => spell.level === 0)}
          <section class="spell-level" aria-labelledby={uid + '-cantrips'}>
            <div class="level-bar"><h3 id={uid + '-cantrips'}>Trucchetti</h3></div>
            {@render spellList(spells.filter(spell => spell.level === 0))}
          </section>
        {/if}
        {#each ordinaryLevels.filter(level => !magicFiltered || spells.some(spell => spell.level === level && spell.ordinary)) as spellLevel (spellLevel)}
          {@const pools = ordinarySlots.filter(pool => pool.slotLevel === spellLevel)}
          <section class="spell-level" aria-label={`Incantesimi di livello ${spellLevel}`}>
            {#each pools as pool (pool.id)}
              {@render levelHeading(pool, `Livello ${levelLabel(spellLevel)}`)}
            {:else}
              <h3 class="level-bar">Livello {levelLabel(spellLevel)}</h3>
            {/each}
            {@render spellList(spells.filter(spell => spell.level === spellLevel && spell.ordinary))}
          </section>
        {/each}
        {#if (!magicFiltered && pactSlots.length) || pactSpells.length}
          <section class="spell-level pact" aria-label="Magia del Patto">
            {#each pactSlots as pool (pool.id)}
              {@render levelHeading(pool, pool.slotLevel ? `Magia del Patto · ${levelLabel(pool.slotLevel)}` : 'Magia del Patto')}
              {#if pool.recoveries?.length}<p class="support pact-recovery">
                {#each pool.recoveries as {rest} (rest)}
                  <Icon name={rest === 'short' ? 'rest-short' : 'rest-long'} size={15} />
                {/each}
                Recupero · {pool.recoveries.map(({rest}) => restNames[rest]).join(' · ')}
              </p>{/if}
            {:else}
              <h3 class="level-bar">Magia del Patto</h3>
            {/each}
            {#each [...new Set(pactSpells.flatMap(spell => spell.level ?? []))].sort((a, b) => a - b) as spellLevel (spellLevel)}
              <h4>Livello {levelLabel(spellLevel)}</h4>
              {@render spellList(pactSpells.filter(spell => spell.level === spellLevel))}
            {/each}
          </section>
        {/if}
        {#if spells.some(spell => spell.level == null)}
          <section class="spell-level">
            <h3 class="level-bar">Altri incantesimi</h3>
            {@render spellList(spells.filter(spell => spell.level == null))}
          </section>
        {/if}
      </div>
    {:else if !magicFiltered}
      <p class="support">Nessun incantesimo collegato alla scheda.</p>
    {/if}
  </section>
{:else if page === 'inventory' && sheet.status === 'active'}
  <InventoryPage {campaignId} {characterId} {revision} {runtime} {onUpdate} onRuntime={onCommand} restId={restView?.pending.find(r=>r.kind==='short')?.restId}/>
{:else if page === 'inventory'}
  <section class="sheet-domain inventory-domain" aria-labelledby={uid + '-inventory'}>
    <div class="chapter-opening"><h2 class="chapter-title" id={uid + '-inventory'}>Inventario</h2></div>
    <aside class="domain-aside" aria-labelledby={uid + '-purse'}>
      <div class="purse">
        <div class="casting-heading"><Icon name="currency" size={21} /><h3 id={uid + '-purse'}>Borsa</h3></div>
        {#if coinState}
          <dl class="recoveries currency">
            {#each coins as [key, name] (key)}
              <div class="recovery-row"><dt>{name}</dt><dd>{coinState[key]}</dd></div>
            {/each}
          </dl>
        {:else}<p class="support">Saldo non disponibile.</p>{/if}
      </div>
    </aside>
    <div class="domain-columns">
      <section class="weapon" aria-labelledby={uid + '-weapon'}>
        <div class="level-bar"><h3 id={uid + '-weapon'}>Armi</h3></div>
        <ul class="weapon-list">
          {#each weapons as entry (entry.id)}
            {@const favorite = entry.favorite}
            <li class="weapon-card">
              <div class="weapon-title">
                <button type="button" class="weapon-lookup" aria-haspopup="dialog" onclick={event => openDetail(entry, event.currentTarget, itemCharge(entry))}>
                  <Icon name={entry.icon} size={21} /><span class="lookup-main"><span class="lookup-name">{entry.name}</span>
                    {#if entry.source}<small>{entry.source}</small>{/if}</span><Icon name="chevron-right" size={15} />
                </button>
                {#if favorite && canFavorite}
                  <FavoriteToggle opensDetail name={entry.name} active={favoriteIds.has(favorite.id)}
                    ontoggle={opener => favoriteClick(entry, opener)} />
                {/if}
              </div>
              <dl class="metrics weapon-metrics">
                {#if favorite?.attackBonus != null}<div><dt>A colpire</dt><dd>{signed(favorite.attackBonus)}</dd></div>{/if}
                {#if favorite?.damage.length}<div><dt>Danno</dt><dd>{favorite.damage.map(part => `${part.formula} ${part.damageType}`).join(' · ')}</dd></div>{/if}
                {#each sheet.evaluation?.stats?.weaponMasteries?.filter(mastery => entry.pin && referenceKey(mastery.entry) === referenceKey(entry.pin)) ?? [] as mastery (referenceKey(mastery.mastery))}
                  {@const name = sourceName(mastery.mastery, references)}
                  {#if name}<div><dt>Maestria</dt><dd>{name}</dd></div>{/if}
                {/each}
                {#if entry.item && entry.item.quantity > 1}<div><dt>Quantità</dt><dd>{entry.item.quantity}</dd></div>{/if}
                {#if itemCharge(entry)}
                  {@const charge = itemCharge(entry)!}
                  <div><dt>Cariche</dt><dd>{charge.current} / {charge.maximum}</dd></div>
                {/if}
              </dl>
            </li>
          {:else}<li class="support">Nessuna arma registrata.</li>
          {/each}
        </ul>
      </section>
      <section class="equipment" aria-labelledby={uid + '-equipment'}>
        <div class="level-bar"><h3 id={uid + '-equipment'}>Equipaggiamento</h3><span class="support">Quantità</span></div>
        <ul class="lookup-list">
          {#each gear as item (item.id)}
            {@const charge = itemCharge(item)}
            <li class="lookup-row">
              <button type="button" class="lookup" aria-haspopup="dialog" onclick={event => openDetail(item, event.currentTarget, charge)}>
                <span class="lookup-icon"><Icon name={item.icon} size={19} /></span>
                <span class="lookup-main"><span class="lookup-name">{item.name}</span>
                  {#if charge}<small>Cariche · {charge.current}/{charge.maximum}</small>{/if}
                  {#if item.summary}<small>{item.summary}</small>{/if}
                </span>
                <span class="lookup-note quantity">{item.item?.quantity}</span>
                <Icon name="chevron-right" size={15} />
              </button>
            </li>
          {:else}<li class="support">Nessun bene registrato.</li>
          {/each}
        </ul>
      </section>
    </div>
  </section>
{:else}
  <div class="sheet-domain profile-domain">
    {#if rest}{@render recovery()}{/if}
    <section aria-labelledby={uid + '-profile'}>
      <h2 class="chapter-title" id={uid + '-profile'}>Profilo</h2>
      <div class="profile-layout">
        <div class="biography">
          <h3>{sheet.name}</h3>
          {#if classSummary}<p class="support">{classSummary}</p>{/if}
          {#if portrait && sheet.status !== 'active'}
            <img class="game-sheet-portrait" src={portrait} alt={`Illustrazione di ${sheet.name}`} />
          {/if}
          {#if profile?.backstory}
            <section aria-labelledby={uid + '-story'}>
              <h3 id={uid + '-story'}>Storia</h3>
              <div class="reading-prose"><Backstory value={profile.backstory} /></div>
            </section>
          {/if}
          {#each notes as {key, label} (key)}
            <section><h3>{label}</h3><p class="reading-prose">{profile?.[key]}</p></section>
          {/each}
        </div>
        <div class="profile-core">
          <h3>Identità</h3>
          <dl class="recoveries identity">
            {#each originPins as pin (referenceKey(pin))}
              {@const entry = pageEntry(pin)}
              <div class="recovery-row">
                <dt>{{class: 'Classe', subclass: 'Sottoclasse', species: 'Specie', lineage: 'Lignaggio', background: 'Background'}[pin.kind ?? '']}</dt>
                <dd><button class="source-link" type="button" aria-haspopup="dialog"
                  onclick={event => openDetail(entry, event.currentTarget)}>{entry.name}</button></dd>
              </div>
            {/each}
            {#if level != null}<div class="recovery-row"><dt>Livello totale</dt><dd>{level}</dd></div>{/if}
            {#each identity as {label,value} (label)}<div class="recovery-row"><dt>{label}</dt><dd>{value}</dd></div>{/each}
          </dl>
        </div>
      </div>
    </section>
    {#if isDm || (isOwner && sheet.status === 'active')}
      <CharacterProfileEditor {campaignId} {characterId} {revision} {onUpdate} />
    {/if}
    {#if isOwner && sheet.status === 'active'}
      <CharacterIllustration {campaignId} {characterId} {portrait} {revision} shortcut={illustrationShortcut} {onUpdate} />
      <CharacterDisclosures {campaignId} {characterId} {revision} {people} {onUpdate} />
    {/if}
    {#if isDm}
      <MigrationControls {campaignId} {characterId} revision={sheet.revision} references={sheet.references} {isDm} {onUpdate} />
      {#if sheet.status === 'active'}
        <OperationalGrantControls {campaignId} {characterId} {revision} {onUpdate} />
      {/if}
    {/if}
    {#if !rest}{@render recovery()}{/if}
  </div>
{/if}

{#if commandError && !selected}
  <p class="campaign-problem" role="alert">{commandError}</p>
{/if}

{#if selected}
  {@const entry = selected.entry}
  {@const favorite = entry.favorite}
  <CompanionDialog title={entry.name} onclose={closeDetail} busy={writing || castingBusy} wide={casting} contained={casting}>
    {#if casting && entry.pin}
      {#await import('./magic/CastWorkspace.svelte')}
        <p class="support" role="status">Apertura del lancio…</p>
      {:then {default:Workspace}}
        <Workspace {campaignId} {characterId} {isDm} spell={entry.pin} {runtime}
          bind:busy={castingBusy} onExit={closeCast} onCommitted={castChanged} />
      {:catch}
        <p class="campaign-problem" role="alert">Il dialogo di lancio non è disponibile. Riapri la voce per riprovare.</p>
      {/await}
    {:else}
    <div class="detail-content" aria-busy={writing} data-pwa-update-blocked={writing ? '' : undefined}>
      {#if selectedActivation}
        {@const activation = selectedActivation}
        <div class="detail-activation">
          <dl class="detail-facts">
            {#if activation.active}<div><dt>Stato</dt><dd>Attivo</dd></div>{/if}
            {#if activation.currentOption}<div><dt>Scelta attuale</dt><dd>{activation.currentOption.name}</dd></div>{/if}
            {#if activation.bonusAction}<div><dt>Attivazione</dt><dd>Azione bonus</dd></div>{/if}
            {#if activation.durationRounds}<div><dt>Durata</dt><dd>{activation.durationRounds} round</dd></div>{/if}
            {#if activationCost && activation.cost}
              <div><dt>{resourceName(activationCost)}</dt><dd>{activationCost.current} / {activationCost.maximum} · Costo {activation.cost.amount}</dd></div>
            {/if}
            {#each activation.contributions as contribution (contribution.stat)}
              <div>
                <dt>{activationStatistics[contribution.stat]}</dt>
                <dd>{contribution.operation === 'advantage' ? 'Vantaggio' : contribution.value == null ? '—' :
                  signed(contribution.value) + (contribution.stat.startsWith('movement.') ? ' ft' : '')}</dd>
              </div>
            {/each}
          </dl>
          {#if activation.currentOption?.description}
            <details class="option-detail">
              <summary>Effetto della scelta attuale</summary>
              <p class="reading-prose">{activation.currentOption.description}</p>
            </details>
          {/if}
          {#if activation.blockedReason}
            <p class="support" role="status">{blockedActivation[activation.blockedReason]}</p>
          {/if}
          {#if activation.canActivate}
            {#if activation.confirmRequirements}
              <label class="activation-confirm"><input type="checkbox" bind:checked={confirmRequirements} /> Confermo che i requisiti della capacità sono soddisfatti al tavolo.</label>
            {/if}
            {#if activation.confirmBonusAction}
              <label class="activation-confirm"><input type="checkbox" bind:checked={confirmBonusAction} /> Confermo l’azione bonus al tavolo.</label>
            {/if}
            <button type="button" class="shell-button shell-primary"
              disabled={writing || (activation.confirmRequirements && !confirmRequirements) || (activation.confirmBonusAction && !confirmBonusAction)}
              onclick={() => command({kind: 'activateAbility', reference: activation.reference,
                expectedTurn: activation.expectedTurn, confirmRequirements, confirmBonusAction})}>Attiva</button>
          {:else if activation.canEnd}
            <div class="detail-actions">
              <button type="button" class="shell-button" disabled={writing}
                onclick={() => command({kind: 'endAbility', reference: activation.reference})}>Termina</button>
              {#if activation.endsOnTableEvent === 'twoHandedWeaponAttack'}
                <button type="button" class="shell-button" disabled={writing}
                  onclick={() => command({kind: 'endAbility', reference: activation.reference, event: 'twoHandedWeaponAttack'})}>
                  Registra attacco a due mani e termina
                </button>
              {/if}
            </div>
          {/if}
        </div>
      {/if}
      {#if entry.pin}
        {#if detailError}
          <p class="campaign-problem" role="alert">{detailError}</p>
          <button type="button" class="shell-button" onclick={() => entry.pin && loadDetail(entry.pin)}>Riprova</button>
        {:else if detail}
          {#if page === 'magic' && entry.pin.kind === 'spell'}
            <SpellFacts data={detail.data} />
            {#if sheet.status === 'active' && (isOwner || isDm)}
              <div class="detail-actions">
                <button type="button" class="shell-button shell-primary" bind:this={castTrigger}
                  onclick={() => { casting = true; }}>Lancia incantesimo</button>
              </div>
            {/if}
          {/if}
          {#if detail.description}<p class="reading-prose" lang={detail.language}>{detail.description}</p>{/if}
          {#if Object.keys(detail.data).length}
            <details class="option-detail detail-catalog">
              <summary>Dati completi</summary>
              <EntryFacts data={detail.data} language={detail.language} />
            </details>
          {/if}
        {:else}<p class="support" role="status">Caricamento della voce…</p>{/if}
        <p class="support">Fonte · {entry.pin.sourceName ?? entry.pin.packId} · {entry.pin.packVersion} · Revisione {entry.pin.revision}</p>
      {:else if entry.summary}
        <p class="reading-prose">{entry.summary}</p>
      {/if}
      {#if entry.item}
        <dl class="detail-facts"><div><dt>Quantità</dt><dd>{entry.item.quantity}</dd></div></dl>
        {#if isDm && sheet.mode === 'transcription' && !entry.item.reference}
          <button type="button" class="shell-button" disabled={writing || Boolean(savedDefinition)}
            onclick={() => saveDefinition(entry)}>Salva definizione</button>
          {#if savedDefinition}<p class="campaign-feedback" role="status">{savedDefinition}</p>{/if}
        {/if}
      {/if}
      {#if selectedResource}
        {@const pool = selectedResource}
        <dl class="detail-facts"><div><dt>Disponibili</dt><dd aria-live="polite">{pool.current} / {pool.maximum}</dd></div></dl>
        <div class="detail-actions">
          {#if runtime?.capabilities.spendResource && pool.canSpend !== false}
            <button type="button" class="shell-button" disabled={writing || pool.current === 0}
              onclick={() => command({kind: 'spendResource', resourceId: pool.id, amount: 1})}>
              {isSlot(pool) ? 'Usa uno slot' : 'Consuma un utilizzo'}
            </button>
          {/if}
          {#if runtime?.capabilities.recoverResource}
            <button type="button" class="shell-button" disabled={writing || (pool.recoverable ?? pool.maximum - pool.current) <= 0}
              onclick={() => command({kind: 'recoverResource', resourceId: pool.id, amount: 1})}>
              {isSlot(pool) ? 'Recupera uno slot' : 'Ripristina un utilizzo'}
            </button>
          {/if}
        </div>
        {#if runtime?.capabilities.correctResource}
          <details class="option-detail">
            <summary>Correggi riserva</summary>
            <div class="die-choices">
              <label for={uid + '-current'}>Disponibili</label>
              <input id={uid + '-current'} type="number" min="0" max={correctionMaximum} step="1" bind:value={correctionCurrent} />
              <label for={uid + '-maximum'}>Massimo</label>
              <input id={uid + '-maximum'} type="number" min="0" max="4294967295" step="1" bind:value={correctionMaximum} />
            </div>
            <button type="button" class="shell-button" disabled={writing || !validCorrection(correctionCurrent, correctionMaximum)}
              onclick={() => {
                if (validCorrection(correctionCurrent, correctionMaximum)) {
                  void command({kind: 'correctResource', resourceId: pool.id, current: correctionCurrent!, maximum: correctionMaximum!});
                }
              }}>Salva correzione</button>
          </details>
        {/if}
      {/if}
      {#if selectedConversion && runtime?.capabilities.convert}
        {@const conversion = selectedConversion}
        <button type="button" class="shell-button shell-primary" disabled={writing}
          onclick={() => submitConversion(conversion)}>
          {needsConversionAttestation(conversion) ? 'Conferma conversione per il turno' : 'Conferma conversione'}
        </button>
      {/if}
      {#if selectedBonusRecovery && runtime?.capabilities.activateAbility}
        {@const recovery = selectedBonusRecovery}
        <button type="button" class="shell-button shell-primary" disabled={writing}
          onclick={() => command({
            kind:'recoverWithAbility', source: recovery.source, expectedTurn: recovery.expectedTurn,
            confirmBonusAction: recovery.confirmBonusAction,
          }, true)}>
          {recovery.confirmBonusAction ? 'Conferma l’azione bonus al tavolo' : 'Usa l’azione bonus'}
        </button>
      {/if}
      {#if page === 'magic' && detail && entry.pin?.kind === 'spell' && isDm && runtime}
        <OpenSpellReaction {campaignId} {characterId} spell={entry.pin} {...spellReaction(detail.data)}
          context={runtime} {revision} onUpdate={castChanged} />
      {/if}
      {#if favorite && canFavorite}
        {@const marked = favoriteIds.has(favorite.id)}
        <div class="favorite-detail-action">
          <button type="button" class="favorite-detail-toggle" aria-pressed={marked} disabled={writing}
            onclick={() => command({kind: 'setFavorite', favoriteId: favorite.id, selected: !marked})}>
            <Star size={18} fill={marked ? 'currentColor' : 'none'} aria-hidden="true" />
            {marked ? 'Rimuovi dai preferiti' : 'Aggiungi ai preferiti'}
          </button>
        </div>
      {/if}
      {#if commandError}<p class="campaign-problem" role="alert">{commandError}</p>{/if}
    </div>
    {/if}
  </CompanionDialog>
{:else if magicArchive}
  <CompanionDialog title={magicArchive.preview.option.spellName} onclose={closeCast} busy={castingBusy} wide contained>
    {#await import('./magic/CastWorkspace.svelte')}
      <p class="support" role="status">Apertura del lancio…</p>
    {:then {default:Workspace}}
      <Workspace {campaignId} {characterId} {isDm} spell={magicArchive.selection.spell} {runtime} existing={magicArchive}
        bind:busy={castingBusy} onExit={closeCast} onCommitted={castChanged} />
    {:catch}
      <p class="campaign-problem" role="alert">Il dialogo di lancio non è disponibile. Riapri la voce per riprovare.</p>
    {/await}
  </CompanionDialog>
{/if}

<style>
  .magic-tools { display: grid; gap: .6rem; margin-block-start: var(--space-4); }
  .spell-filters { border: 1px solid var(--border); border-radius: var(--radius-control); padding: .3rem .72rem; }
  .spell-filters summary { cursor: pointer; color: var(--accent); font-weight: 620; padding: .48rem 0; min-height: var(--control-min); }
  .spell-filters summary span { color: var(--muted); font-weight: 400; }
  .spell-filter-fields { display: flex; flex-wrap: wrap; align-items: end; gap: .48rem; padding: .45rem 0 .65rem; }
  .spell-filter-fields label { display: grid; gap: .22rem; flex: 1 1 8rem; font-size: var(--caption-size); }
  .spell-filter-fields select, .spell-filter-fields input {
    width: 100%; min-width: 0; min-height: var(--control-min); border: 1px solid var(--border-strong);
    border-radius: var(--radius-control); background: var(--bg); color: var(--ink); padding: .4rem .5rem; font: inherit;
  }
  .sheet-domain { width: min(100%, 70rem); margin-inline-end: auto; }
  .section-top { padding-block-end: var(--space-3); border-block-end: 1px solid var(--border-strong); }
  .section-top h2 { margin: 0; font: var(--weight-regular) var(--section-size) / var(--section-line-height) var(--heading); }
  .section-top p { overflow-wrap: anywhere; margin: var(--space-1) 0 0; color: var(--muted); font-size: var(--control-size); }
  h3 { margin: 0; font: var(--weight-regular) var(--subsection-size) / var(--subsection-line-height) var(--heading); }
  .domain-columns, .rest-layout { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: clamp(2rem, 5vw, 4.5rem); }
  .domain-aside, .rest-ledger, .rest-options { min-width: 0; }
  .domain-aside { padding-block: var(--space-4); }
  .purse { display: flex; flex-wrap: wrap; gap: var(--space-3); align-items: center; border-block: 1px solid var(--border-strong); padding-block: var(--space-2); }
  .purse .currency { margin: 0; display: flex; flex: 1; justify-content: space-around; flex-wrap: wrap; gap: var(--space-2); }
  .currency .recovery-row { display: flex; flex-direction: column-reverse; gap: 0; border: 0; }
  .currency dt { color: var(--muted); font-size: var(--caption-size); }
  .currency dd { font-size: 1.4rem; }

  .support { color: var(--muted); font-size: var(--control-size); margin-block: var(--space-2) 0; }
  .detail-activation { display: grid; justify-items: start; gap: var(--space-2); }
  .detail-activation .detail-facts { width: 100%; }
  .detail-activation .detail-facts dd { max-inline-size: 65%; flex-shrink: 0; text-align: end; }
  .activation-confirm { display: flex; align-items: start; gap: var(--space-2); font-size: var(--control-size); }
  .level-bar { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: var(--space-1) var(--space-3); min-height: 3.2rem; padding-block: var(--space-1); border-block-end: 1px solid var(--border-strong); }
  .level-bar .support { margin: 0; }
  .casting-sources {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 20rem), 1fr));
    gap: var(--space-3);
    margin-block-start: var(--space-4);
  }
  .casting-source { padding: var(--space-3) 0; border-block: 1px solid var(--border-strong); }
  .casting-metrics dd { font-size: clamp(1.25rem, 2.5vw, 1.75rem); }
  .casting-metrics dt { padding-block-end: var(--space-1); }
  .casting-heading { display: flex; align-items: center; gap: var(--space-2); }
  .casting-heading :global(svg) { color: var(--accent); }
  .casting-source .casting-heading :global(svg) { color: var(--magic); }
  .spellbook { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); align-items: start; gap: var(--space-4) var(--space-6); margin-block-start: var(--space-4); }
  .spell-level .level-bar { min-height: 3.35rem; }
  .spell-level h3 { color: var(--accent); }
  .weapon, .equipment { min-width: 0; }
  .lookup-list, .weapon-list { list-style: none; margin: 0; padding: 0; }
  .lookup-row { display: flex; align-items: center; gap: var(--space-1); border-block-end: 1px solid var(--border); }
  .lookup {
    display: grid;
    grid-template-columns: 2rem minmax(0, 1fr) minmax(0, max-content) auto;
    gap: var(--space-1) var(--space-2);
    align-items: center;
    flex: 1;
    min-width: 0;
    min-height: var(--control-min);
    padding: var(--density-padding) var(--space-1);
    border: 0;
    border-radius: var(--radius-control);
    text-align: left;
    background: transparent;
    color: var(--muted);
  }
  .lookup:hover { background: var(--surface); }
  .lookup:focus-visible { outline-offset: -2px; }
  .lookup-icon { color: var(--accent); display: grid; place-items: center; }
  .magic-domain .lookup-icon { color: var(--magic); }
  .lookup-main { display: grid; gap: .14rem; min-width: 0; }
  .lookup-name { color: var(--ink); font: var(--weight-regular) 1.12rem / 1.2 var(--heading); overflow-wrap: anywhere; }
  .lookup small, .weapon-lookup small, .lookup-note { font-size: var(--caption-size); }
  .lookup-note { text-align: end; }
  .quantity { color: var(--ink); font-variant-numeric: var(--numeric); }
  .slot-counter {
    --pool-color: var(--magic);
    display: flex;
    width: 100%;
    flex-wrap: wrap;
    justify-content: space-between;
    align-items: center;
    gap: var(--space-2);
    min-height: var(--control-min);
    padding: 0;
    border: 0;
    background: transparent;
    color: inherit;
    font: inherit;
    text-align: start;
  }
  .slot-counter:hover { color: var(--ink); }
  .slot-counter :global(.counter) { font-family: var(--sans); }
  .pact h4 { margin-block: var(--space-3) 0; color: var(--muted); font-weight: var(--weight-medium); }
  .magic-domain .lookup > :global(svg), .inventory-domain .lookup > :global(svg) { grid-column: -2; }
  .pact .level-bar { border-color: color-mix(in srgb, var(--magic) 62%, var(--border)); }
  .pact-recovery { display: flex; flex-wrap: wrap; gap: var(--space-1); align-items: center; }
  .metrics { display: flex; flex-wrap: wrap; gap: var(--space-2) var(--space-4); margin: var(--space-2) 0 0; }
  .casting-metrics { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: var(--space-2); }
  .weapon-metrics { display: grid; grid-template-columns: repeat(auto-fit, minmax(6.5rem, 1fr)); }
  .metrics dt { color: var(--muted); font-size: var(--caption-size); }
  .metrics dd { margin: 0; font-weight: var(--weight-semibold); font-variant-numeric: var(--numeric); }
  .weapon-list { display: grid; gap: var(--space-2); margin-block-start: var(--space-2); }
  .weapon-card { padding-block: var(--space-2) var(--space-4); border-bottom: 1px solid var(--border); }
  .weapon-metrics dd { font-size: 1.125rem; }
  .weapon-title { display: flex; align-items: center; gap: var(--space-2); }
  .weapon-lookup {
    flex: 1;
    display: grid;
    grid-template-columns: 2rem minmax(0, 1fr) auto;
    align-items: center;
    text-align: start;
    gap: var(--space-2);
    min-height: var(--control-min);
    min-width: 0;
    padding: var(--space-1);
    background: transparent;
    border: 0;
    border-radius: var(--radius-control);
    color: var(--muted);
  }
  .weapon-lookup:hover { background: var(--raised); }
  .weapon-lookup > :global(svg:first-child) { color: var(--accent); }
  .profile-layout { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: var(--space-6); margin-block-start: var(--space-5); }
  .biography > h3 { font-size: clamp(1.75rem, 3vw, 2.5rem); overflow-wrap: anywhere; }
  .biography section { margin-top: var(--space-5); }
  .biography .reading-prose { margin: var(--space-2) 0 0; max-width: 52ch; }
  .biography .reading-prose::first-letter { float: left; padding: .08em .12em 0 0; color: var(--accent); font: 3em/.8 var(--heading); }
  .profile-core .identity { max-width: 35rem; }
  .profile-domain > * + * { margin-block-start: clamp(1.5rem, 4vw, 3rem); }
  .rest-top h2 { scroll-margin-block: 10rem 6rem; }
  .rest-top { display: flex; flex-wrap: wrap; justify-content: space-between; align-items: end; gap: var(--space-3); }
  .segments { display: flex; gap: var(--space-1); padding: .2rem; border: 1px solid var(--border); border-radius: var(--radius-control); }
  .segments button { display: flex; gap: var(--space-1); align-items: center; justify-content: center; padding-inline: var(--space-3); min-height: 2rem; background: transparent; color: var(--muted); border: 0; border-radius: var(--radius-control); font: var(--weight-medium) var(--control-size) / var(--control-line-height) var(--sans); }
  .segments button:hover { color: var(--ink); }
  .segments button[aria-pressed='true'] { background: var(--selection); color: var(--on-selection); }
  .rest-layout { padding-block-start: var(--space-4); grid-template-columns: repeat(2, minmax(0, 1fr)); }
  .recovery-row { display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: var(--space-2) var(--space-4); align-items: center; padding: var(--space-2) 0; border-bottom: 1px solid var(--border); }
  .recovery-row dt { font-weight: var(--weight-medium); }
  .recovery-row dd { margin: 0; color: var(--ink); text-align: end; font-variant-numeric: var(--numeric); }
  .identity .recovery-row { grid-template-columns: minmax(0, 1fr) minmax(0, 1.25fr); }
  .identity dt { color: var(--muted); }
  .option-detail[open] summary::after { content: '−'; }
  .rest-authority { display: flex; align-items: start; gap: var(--space-2); margin: var(--space-4) 0 0; padding-block-start: var(--space-2); color: var(--muted); font-size: var(--control-size); }
  .rest-authority :global(svg) { flex-shrink: 0; margin-top: .13rem; }
  @media (max-width: 48rem) {
    .domain-columns, .rest-layout, .spellbook { grid-template-columns: minmax(0, 1fr); gap: var(--space-4); }
    .domain-aside { padding-block-start: 0; }
  }
  @media (max-width: 36rem) {
    .domain-aside .purse { display: block; }
    .purse .currency { display: grid; grid-template-columns: repeat(5, minmax(0, 1fr)); margin-block-start: var(--space-2); gap: var(--space-1); }
    .purse .currency dt { font-size: .75rem; }
    .profile-layout { grid-template-columns: minmax(0, 1fr); gap: var(--space-3); }

    .lookup { grid-template-columns: 1.5rem minmax(0, 1fr) auto; }
    .magic-domain .lookup > :global(svg) { grid-row: 1 / span 2; grid-column: 3; }
    .magic-domain .lookup-note { text-align: start; grid-row: 2; grid-column: 2; }
    .inventory-domain .lookup { grid-template-columns: 1.5rem minmax(0, 1fr) auto auto; }
  }
  @media (pointer: coarse) {
    .slot-counter, .segments button { min-height: var(--control-min); }
  }

  .source-link { border: 0; background: transparent; padding: 0; color: var(--accent); text-align: end; }
  .source-link:hover { text-decoration: underline; }
  .detail-content { overflow-wrap: anywhere; }
  .detail-catalog { margin-block: var(--space-3); }
  .detail-facts, .detail-actions { margin-block: var(--space-3); }
  .detail-facts div { display: flex; gap: var(--space-2); justify-content: space-between; border-block-end: 1px solid var(--border); }
  .detail-facts dd { margin: 0; font-variant-numeric: var(--numeric); }
  .detail-actions { display: flex; flex-wrap: wrap; gap: var(--space-2); }
  .favorite-detail-action { border-block-start: 1px solid var(--border); padding-block-start: var(--space-3); margin-block-start: var(--space-3); }
  .favorite-detail-toggle { display: inline-flex; gap: var(--space-2); align-items: center; padding: var(--space-1); min-height: var(--control-min); border: 0; background: transparent; color: var(--accent); }
</style>
