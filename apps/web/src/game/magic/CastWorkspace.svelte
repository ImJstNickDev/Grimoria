<script lang="ts">
  import { getContext, onMount, tick } from 'svelte';
  import { rollRevisionContext } from '../../narrative/rolls';
  import { referenceKey, type EntryRef } from '../../builder/api';
  import { formatCoins } from '../../catalog/money';
  import { readRuntime, type RuntimeView } from '../runtime-api';
  import { readEffects } from '../effects-api';
  import { damageTypes, type DamageType, type HitPointContext } from '../hp-model';
  import { ApiError, errorMessage } from '../../ui/api';
  import { readCreatedObjects } from '../../combat/created-objects';
  import type { CreatedObjectCollection } from '../../combat/model';
  import Icon from '../../ui/Icon.svelte';
  import { newCommandId } from '../command';
  import {
    castCommand, previewCast, readCastOptions, readMagicSheet, readSavingThrowReceipts, requestCastSavingThrow, spellReference,
    type Attestations, type CastResultKind, type PhysicalDie, type PostRollOption, type CastOptions, type CastOption, type CastOperation, type CastPreview, type CastRecord,
    type CastSelection, type CastTarget, type CastDamageComponent, type MaterialPartSelection, type SavingThrowReceipt,
    type CreatedMaterialSelection,
  } from './api';
  import {
    castOptionKey, castOptionLabel, castSourceKey, castTime, castingTerms, magicPoints, materialTiming, resultKinds, rollBounds, spellAbility,
  } from './presentation';
  import CastMaterialParts from './CastMaterialParts.svelte';
  import CreatedMaterialPicker from './CreatedMaterialPicker.svelte';
  import CastDamageFields from './CastDamageFields.svelte';
  import CastSummary from './CastSummary.svelte';
  import MetamagicReroll from './MetamagicReroll.svelte';
  import PhysicalDice from './PhysicalDice.svelte';

  let {campaignId, characterId, spell, runtime, existing, reactionId, isDm = false, onExit, onCommitted, busy = $bindable(false)}: {
    campaignId: string; characterId: string; spell: EntryRef; runtime: RuntimeView | null;
    existing?: CastRecord; reactionId?: string; isDm?: boolean; onExit: () => void; onCommitted: () => void; busy?: boolean;
  } = $props();

  let options = $state<CastOptions | null>(null);
  let preview = $state<CastPreview | null>(null);
  let record = $state<CastRecord | undefined>(undefined);
  let source = $state('');
  let option = $state('');
  let targetSelector = $state('');
  let targetControl = $state<HTMLSelectElement>();
  let described = $state('');
  let markedTargets = $state<CastTarget[]>([]);
  let distribute = $state(false);
  let allocations = $state<Record<string, number | undefined>>({});
  let resultKind = $state<CastResultKind | ''>('');
  let damageComponents = $state<CastDamageComponent[] | undefined>();
  let damageScalingComponent = $state<number | undefined>();
  let summonVariant = $state<string | undefined>();
  let variantSpell = '';
  let resultTarget = $state('');
  let savingThrowReceipts = $state<SavingThrowReceipt[]>([]);
  let selectedSavingThrow = $state('');
  let savingThrowReceiptError = $state('');
  let savingThrowReload = $state(0);
  let savingThrowPending = $state(false);
  let canRequestSavingThrow = $state(false);
  const rollRevision = getContext<(() => number) | undefined>(rollRevisionContext);
  let moreResults = $state(false);
  let metamagic = $state('');
  let chosenMetaTargets = $state<string[]>([]);
  let fromDamage = $state('');
  let toDamage = $state('');
  let rollDice = $state<PhysicalDie[]>([]);
  let includeDice = $state(false);
  let attackMissed = $state(false);
  const elements: DamageType[] = ['acid','cold','fire','lightning','poison','thunder'];
  let exceptionReason = $state('');
  let component = $state('');
  let requiredFocusId = $state('');
  let materialParts = $state<MaterialPartSelection[]>([]);
  let createdOrigin = $state<CreatedMaterialSelection>();
  let creationObjects = $state.raw<CreatedObjectCollection['objects']>([]);
  let recordedAction = $state<string | undefined>();
  let turnPool = $state<string | undefined>();
  let consumeOptionalMaterial = $state(false);
  let attestations = $state<Attestations>({voice: false, hands: false, material: false, ritualTime: false, tableTurn: false});
  let replaceConcentration = $state(false);
  let replaceForLongCast = $state(false);
  let elapsedAttested = $state(false);
  let contactThroughout = $state(false);
  let castingDie = $state<number | undefined>();
  let nextTurnAttested = $state(false);
  let finalAction = $state<string | undefined>();
  let recordedFinalAction = $state<string | undefined>();
  let concentrationName = $state('');
  let result = $state<number | undefined>();
  let error = $state('');
  let previewError = $state('');
  let readingPreview = $state(false);
  let loading = $state(true);
  let advanced = $state(false);
  let reload = $state(0);
  let draftNeedsRefresh = false;
  let focusedHeading = $state<HTMLHeadingElement>();
  const commandIds = new Map<string, string>();

  const sourceRows = $derived([...new Map((options?.options ?? []).map(row => [castSourceKey(row), row])).values()]);
  const rows = $derived((options?.options ?? []).filter(row => castSourceKey(row) === source));
  const hasAlternativeTimes = $derived(rows.some(row => row.castingTimeVariant != null));
  const chosen = $derived(rows.find(row => castOptionKey(row) === option));
  const fixedSelfTarget = $derived(chosen?.targetScope === 'self');
  const metamagicOptions = $derived(options?.metamagic.filter(row =>
    (chosen?.compatibleMetamagic ?? []).some(ref => referenceKey(ref) === referenceKey(row.reference))) ?? []);
  const meta = $derived(metamagicOptions.find(row => referenceKey(row.reference) === metamagic));
  const damageUpcast = $derived((meta?.kind === 'twinned' ? preview?.option.damageUpcast : undefined) ?? chosen?.damageUpcast);
  const components = $derived((readingPreview ? chosen?.components : preview?.option.components) ?? chosen?.components);
  const material = $derived(components?.material);
  const activeMaterial = $derived(record?.status === 'casting' ? record.preview.option.components.material : material);
  const canChooseCreatedMaterial = $derived(Boolean(isDm && activeMaterial));
  const createdReady = $derived(!createdOrigin || Boolean(createdOrigin.attested
    && (!activeMaterial?.parts?.length || createdOrigin.partIndex !== undefined)
    && creationObjects.some(row => row.id === createdOrigin?.objectId && row.revision === createdOrigin?.objectRevision)));
  const usesMaterialParts = $derived(Boolean(chosen?.components.material?.parts?.length));
  const perRecipientMaterial = $derived(Boolean(chosen?.components.material?.perRecipientIncludingCaster));
  const activeOption = $derived((readingPreview ? chosen : preview?.option) ?? chosen);
  const requiredFocus = $derived(activeOption?.requiredFocus);
  const requiredFocuses = $derived(requiredFocus ? chosen?.focuses ?? [] : []);
  const selectedFocus = $derived(requiredFocuses.find(row => row.id === requiredFocusId));
  const exceptions = $derived(activeOption?.componentExceptions ?? []);
  const canWildShape = $derived(!options?.inBeastForm
    && exceptions.some(kind => kind === 'beastCasting2014' || kind === 'beastCasting2024'));
  const occupiedHands = $derived(components?.somatic && !material && exceptions.includes('somaticWithOccupiedHands'));
  const consumesMaterial = $derived(material?.optionalConsumption ? consumeOptionalMaterial : Boolean(material?.consumed));
  const requiresMaterial = $derived(Boolean(material && !material.parts?.length
    && (!requiredFocus || material.cost || consumesMaterial)));
  const compatibleFocuses = $derived(!usesMaterialParts && !requiredFocus && material && !material.cost && !consumesMaterial
    ? chosen?.focuses ?? [] : []);
  const materials = $derived(requiresMaterial ? options?.materials ?? [] : []);
  const selectedMaterial = $derived(materials.find(row => component === 'material/' + row.id));
  const movement = $derived(activeOption?.castingTime.unit);
  const actionPayment = $derived(movement === 'action' || chosen?.mode === 'ritual'
    || movement === 'round' || movement === 'minute' || movement === 'hour' || movement === 'day');
  const castingTimeLabel = $derived([castTime(activeOption?.castingTime), activeOption?.additionalCastingMinutes
    ? `${activeOption.additionalCastingMinutes} min` : ''].filter(Boolean).join(' + '));
  const attestCastingTime = $derived(activeOption?.requiresCastingTimeAttestation);
  const attestArmorTraining = $derived(activeOption?.armorTraining === null);
  const attestNoCastingAbility = $derived(chosen?.requiresNoCastingAbilityAttestation === true);
  const limitedTarget = $derived(Boolean(chosen?.targetUsage));
  const identifyTarget = $derived(options?.spellIdentification === true);
  const targetRows = $derived((options?.targets ?? []).filter(row => limitedTarget ? row.kind === 'creature' : !row.tracked));
  const trackedTarget = $derived(limitedTarget && markedTargets.some(target => target.kind === 'creature'
    && targetRows.some(row => row.tracked && row.id === target.id)));
  function targetLabel(row: (typeof targetRows)[number]) {
    const sameName = targetRows.filter(target => target.name === row.name && target.encounterName === row.encounterName);
    const disambiguator = sameName.length > 1 ? ` · ${sameName.indexOf(row) + 1}` : '';
    return `${[row.name, row.creatureType, row.encounterName].filter(Boolean).join(' · ')}${disambiguator}`;
  }
  const castingCheck = $derived(preview?.castingCheck);
  const castingCheckReady = $derived(!castingCheck || (Number.isInteger(castingDie) && castingDie! >= 1 && castingDie! <= castingCheck.sides));
  const mightReplaceConcentration = $derived(Boolean(preview?.replacesConcentration
    || (castingCheck?.mayReplaceConcentration && preview?.concentrationId)));
  const longReplacementConfirmed = $derived(mightReplaceConcentration ? replaceConcentration : replaceForLongCast);
  const selectedTargets = $derived.by<CastTarget[]>(() => {
    if (fixedSelfTarget) return [{kind: 'self'}];
    if (limitedTarget) return markedTargets.filter(target => target.kind === 'creature').slice(-1);
    if (identifyTarget) return markedTargets.slice(-1);
    const object = markedTargets.find(target => target.kind === 'object');
    if (object) return [object];
    const kind = targetSelector === 'description' || targetSelector === 'area' ? targetSelector : undefined;
    const value = described.trim();
    return kind && value ? [...markedTargets, {kind, text: value}] : [...markedTargets];
  });
  const materialRecipients = $derived(perRecipientMaterial
    ? 1 + selectedTargets.filter(target => target.kind !== 'self' && target.kind !== 'area').length : 1);
  const targets = $derived(preview?.option.targetLimit ?? chosen?.targetLimit);
  const metaTargetLimit = $derived(meta?.kind === 'careful' ? chosen?.metaProfile?.charismaLimit ?? 0 : meta?.kind === 'heightened' ? 1 : 0);
  const metaTargetIndices = $derived(selectedTargets.flatMap((target,index) =>
    target.kind !== 'area' && chosenMetaTargets.includes(targetIdentity(target)) ? [index] : []));
  const eligibleDamage = $derived(elements.filter(type => chosen?.metaProfile?.damageTypes.includes(type)));
  const damageOrigin = $derived(fromDamage || eligibleDamage[0]);
  const damageProfile = $derived(record?.preview.option.damageProfile ?? []);
  const reportedDamage = $derived(record?.result?.entries?.some(entry => entry.kind === 'damage') ?? false);
  const sharedDamageReported = $derived(damageProfile.length > 0 && reportedDamage);
  const independentSavePending = $derived(record?.preview.option.savingThrow?.success === 'unchanged'
    && !record?.result?.entries?.some(entry => entry.kind === 'saveTotal'));
  const defaultResultKind = $derived(independentSavePending && reportedDamage ? 'saveTotal'
    : record?.preview.option.formula?.kind ?? (damageProfile.length ? sharedDamageReported ? 'saveTotal' : 'damage' : 'quantity'));
  const activeResultKind = $derived(resultKind || defaultResultKind);
  const saveTargetIndex = $derived(activeResultKind !== 'saveTotal' ? undefined
    : resultTarget === '' ? record?.preview.targets.length === 1 ? 0 : undefined : Number(resultTarget));
  const savingThrowReceipt = $derived(savingThrowReceipts.find(row => row.rollId === selectedSavingThrow));
  $effect(() => {
    const current = record, campaign = campaignId, index = saveTargetIndex;
    rollRevision?.();
    void savingThrowReload;
    selectedSavingThrow = '';
    savingThrowReceipts = [];
    savingThrowPending = false;
    canRequestSavingThrow = false;
    savingThrowReceiptError = '';
    if (!isDm || current?.status !== 'confirmed' || index == null) return;
    const pending = new AbortController();
    void readSavingThrowReceipts(campaign, current.id, index, pending.signal).then(reply => {
      if (!pending.signal.aborted) {
        savingThrowReceipts = reply.choices;
        savingThrowPending = reply.pending;
        canRequestSavingThrow = reply.canRequest;
      }
    }).catch(cause => {
      if (!pending.signal.aborted) savingThrowReceiptError = detail(cause, 'Impossibile leggere i tiri registrati.');
    });
    return () => pending.abort();
  });
  const reportingComponents = $derived(damageProfile.length > 0 && activeResultKind === 'damage' && !sharedDamageReported);
  const postRollOptions = $derived(record?.preview.postRollOptions ?? []);
  const mayRecordDice = $derived(postRollOptions.some(option =>
    (option.kind === 'seeking' && activeResultKind === 'attackTotal') || (option.kind === 'empowered' && activeResultKind === 'damage')));
  const validDice = $derived(!mayRecordDice || !includeDice ||
    (rollDice.length > 0 && rollDice.every(die => Number.isInteger(die.value) && die.value >= 1 && die.value <= die.sides)));
  const missingAllocation = $derived.by(() => {
    if (!distribute || targets?.kind !== 'projectiles') return false;
    const shares = selectedTargets.map(target => allocations[targetIdentity(target)]);
    return !shares.length || shares.some(value => value == null || !Number.isInteger(value) || value <= 0)
      || shares.reduce<number>((sum, value) => sum + (value ?? 0), 0) !== targets.maximum;
  });

  function targetIdentity(target: CastTarget) {
    return target.kind === 'self' ? 'self' : 'id' in target ? `${target.kind}/${target.id}` : `${target.kind}/${target.text}`;
  }
  const selection = $derived.by<CastSelection | null>(() => {
    if (!chosen) return null;
    return {
      spell: spellReference(spell), source: chosen.source, mode: chosen.mode, level: chosen.level,
      resourceId: chosen.resourceId, itemId: chosen.itemId, grantChoiceId: chosen.grantChoiceId ?? undefined, targets: selectedTargets,
      castingTimeVariant: chosen.castingTimeVariant,
      damageScalingComponent, summonVariant,
      allocations: distribute && targets?.kind === 'projectiles' && !missingAllocation
        ? selectedTargets.map(target => allocations[targetIdentity(target)]!) : undefined,
      attestations: {
        voice: attestations.voice, hands: attestations.hands, material: attestations.material,
        ritualTime: attestations.ritualTime, tableTurn: attestations.tableTurn,
        wildShape: attestations.wildShape || undefined,
        occupiedByWeaponOrShield: attestations.occupiedByWeaponOrShield || undefined,
        toolProficiency: attestations.toolProficiency || undefined,
        ownFocusWork: attestations.ownFocusWork || undefined,
        castingTime: attestations.castingTime || undefined,
        armorTraining: attestations.armorTraining || undefined,
        sequenceComplete: attestations.sequenceComplete || undefined,
        noCastingAbility: attestNoCastingAbility ? attestations.noCastingAbility || undefined : undefined,
        trackedCreaturePresent: trackedTarget ? attestations.trackedCreaturePresent || undefined : undefined,
      },
      focusId: requiredFocusId || (component.startsWith('focus/') ? component.slice(6) : undefined),
      materialId: !usesMaterialParts && component.startsWith('material/') ? component.slice(9) : undefined,
      materialParts: usesMaterialParts && materialParts.length
        ? materialParts.filter(row => row.index !== createdOrigin?.partIndex) : undefined,
      createdMaterial: canChooseCreatedMaterial && createdReady ? createdOrigin : undefined,
      consumeOptionalMaterial, metamagic: meta ? [meta.reference] : [], recordedAction, turnPool, reactionId,
      metaChoices: metaTargetLimit > 0 ? {targetIndices:metaTargetIndices} :
        meta?.kind === 'transmuted' ? {fromDamage:damageOrigin || undefined, toDamage:toDamage || undefined} : undefined,
      exceptionReason: chosen.mode === 'dmException' && exceptionReason.trim() ? exceptionReason.trim() : undefined,
    };
  });

  $effect(() => {
    const id = campaignId;
    void reload;
    if (!canChooseCreatedMaterial) return;
    const controller = new AbortController();
    void readCreatedObjects(id, controller.signal).then(result => {
      if (!controller.signal.aborted) {
        creationObjects = result.objects.filter(row => row.state === 'available' && row.materialUse === 'failsSpell');
      }
    }).catch(() => { if (!controller.signal.aborted) creationObjects = []; });
    return () => controller.abort();
  });

  function chooseCreatedMaterial(value?: CreatedMaterialSelection) {
    createdOrigin = value;
    if (value) component = '';
  }

  function selectSource(key: string) {
    source = key;
    damageScalingComponent = undefined;
    metamagic = '';
    chosenMetaTargets = [];
    fromDamage = ''; toDamage = '';
    const available = options?.options.filter(row => castSourceKey(row) === key) ?? [];
    const first = available.find(row => row.available && row.mode !== 'ritual') ?? available.find(row => row.available) ?? available[0];
    option = first ? castOptionKey(first) : '';
    component = '';
    materialParts = [];
    createdOrigin = undefined;
    requiredFocusId = '';
    attestations = {...attestations, toolProficiency: false, ownFocusWork: false, wildShape: false,
      occupiedByWeaponOrShield: false, castingTime: false, ritualTime: false, sequenceComplete: false, noCastingAbility: false, trackedCreaturePresent: false};
    recordedAction = undefined;
    turnPool = undefined;
    consumeOptionalMaterial = false;
    replaceConcentration = false;
    replaceForLongCast = false;
    castingDie = undefined;
  }

  function selectMode(key: string) {
    option = key;
    damageScalingComponent = undefined;
    distribute = false;
    allocations = {};
    metamagic = '';
    chosenMetaTargets = [];
    fromDamage = ''; toDamage = '';
    component = '';
    materialParts = [];
    createdOrigin = undefined;
    requiredFocusId = '';
    attestations = {...attestations, toolProficiency: false, ownFocusWork: false, wildShape: false,
      occupiedByWeaponOrShield: false, castingTime: false, ritualTime: false, sequenceComplete: false, noCastingAbility: false, trackedCreaturePresent: false};
    recordedAction = undefined;
    turnPool = undefined;
    consumeOptionalMaterial = false;
    replaceConcentration = false;
    replaceForLongCast = false;
    castingDie = undefined;
  }

  function restore(config: CastSelection) {
    selectSource(castSourceKey(config));
    option = castOptionKey(config);
    damageScalingComponent = config.damageScalingComponent;
    summonVariant = config.summonVariant;
    distribute = Boolean(config.allocations?.length);
    allocations = Object.fromEntries(config.targets.map((target, index) => [targetIdentity(target), config.allocations?.[index]]));
    const storedOption = options?.options.find(row => castOptionKey(row) === option);
    if (storedOption?.requiredFocus) {
      requiredFocusId = config.focusId ?? '';
      component = config.materialId ? `material/${config.materialId}` : '';
    } else {
      component = config.focusId ? `focus/${config.focusId}` : config.materialId ? `material/${config.materialId}` : '';
    }
    const describedTarget = config.targets.find(target => target.kind === 'description' || target.kind === 'area');
    targetSelector = describedTarget?.kind ?? '';
    described = describedTarget && 'text' in describedTarget ? describedTarget.text : '';
    markedTargets = storedOption?.targetScope === 'self' ? [] : config.targets.filter(target => target !== describedTarget);
    consumeOptionalMaterial = Boolean(config.consumeOptionalMaterial);
    materialParts = config.materialParts ?? [];
    createdOrigin = isDm ? config.createdMaterial : undefined;
    attestations = {...config.attestations};
    recordedAction = config.recordedAction ?? undefined;
    turnPool = config.turnPool ?? undefined;
    exceptionReason = config.exceptionReason ?? '';
    chosenMetaTargets = config.metaChoices?.targetIndices?.flatMap(index =>
      config.targets[index] ? [targetIdentity(config.targets[index])] : []) ?? [];
    fromDamage = config.metaChoices?.fromDamage ?? '';
    toDamage = config.metaChoices?.toDamage ?? '';
    metamagic = config.metamagic[0] ? referenceKey(config.metamagic[0]) : '';
  }

  onMount(() => {
    record = existing;
    void tick().then(() => focusedHeading?.focus({preventScroll: true}));
  });
  $effect(() => {
    const updated = existing;
    const visible = record;
    if (updated && (!visible || (updated.id === visible.id && updated.intentRevision > visible.intentRevision))) record = updated;
  });

  $effect(() => {
    const campaign = campaignId;
    const character = characterId;
    const reference = spell;
    const loadNumber = reload;
    const request = new AbortController();
    loading = true;
    void readCastOptions(campaign, character, reference, request.signal).then(projected => {
      if (request.signal.aborted) return;
      const currentSpell = referenceKey(reference);
      if (currentSpell !== variantSpell) summonVariant = undefined;
      variantSpell = currentSpell;
      options = projected;
      if (loadNumber === 0 && existing?.status === 'prepared') restore(existing.selection);
      else if (!projected.options.some(row => castOptionKey(row) === option)) {
        const first = projected.options.find(row => row.available) ?? projected.options[0];
        selectSource(first ? castSourceKey(first) : '');
      }
    }).catch(cause => {
      if (!request.signal.aborted) error = detail(cause, 'Impossibile leggere le modalità di lancio.');
    }).finally(() => {
      if (!request.signal.aborted) loading = false;
    });
    return () => request.abort();
  });

  $effect(() => {
    const selected = selection;
    const campaign = campaignId;
    const character = characterId;
    const status = record?.status;
    const request = new AbortController();
    previewError = '';
    if (!selected || (status && status !== 'prepared')) {
      preview = null;
      readingPreview = false;
      return;
    }
    readingPreview = true;
    const timer = setTimeout(() => {
      void previewCast(campaign, character, selected, request.signal).then(result => {
        if (!request.signal.aborted) preview = result;
      }).catch(cause => {
        if (!request.signal.aborted) {
          preview = null;
          previewError = detail(cause, 'Impossibile aggiornare l’anteprima.');
        }
      }).finally(() => {
        if (!request.signal.aborted) readingPreview = false;
      });
    }, 140);
    return () => {
      clearTimeout(timer);
      request.abort();
    };
  });

  $effect(() => {
    const current = preview;
    const campaign = campaignId;
    const character = characterId;
    concentrationName = '';
    if (!mightReplaceConcentration || !current?.concentrationId) return;
    const request = new AbortController();
    void readEffects(campaign, character, request.signal).then(result => {
      if (!request.signal.aborted && result.concentration?.id === current.concentrationId) {
        concentrationName = result.concentration.title;
      }
    }).catch(() => { /* Keep the fallback warning if the source cannot be disclosed. */ });
    return () => request.abort();
  });

  function detail(cause: unknown, fallback: string) {
    return cause instanceof ApiError && cause.detail ? cause.detail : errorMessage(cause, fallback);
  }

  function changeTarget(value: string) {
    targetSelector = value;
    contactThroughout = false;
    if (value) markedTargets = markedTargets.filter(target => target.kind !== 'object');
    if (value === 'description' || value === 'area' || !value) return;
    if (value === 'self') {
      if (!markedTargets.some(target => target.kind === 'self')) markedTargets = [...(identifyTarget ? [] : markedTargets), {kind: 'self'}];
    } else {
      const row = targetRows.find(target => `${target.kind}/${target.id}` === value);
      if (row && !markedTargets.some(target => 'id' in target && target.id === row.id)) {
        markedTargets = [...(limitedTarget || identifyTarget || row.kind === 'object' ? [] : markedTargets), {kind: row.kind, id: row.id}];
        attestations.trackedCreaturePresent = false;
      }
    }
    targetSelector = '';
  }

  function targetCaption(target: CastTarget) {
    if ('text' in target) return target.text;
    if (!('id' in target)) return 'Sé stesso';
    const row = targetRows.find(row => row.id === target.id);
    return row ? targetLabel(row) : 'Bersaglio selezionato';
  }

  function sameSelection(stored: CastSelection, chosen: CastSelection) {
    const normalize = (value: CastSelection) =>
      JSON.stringify([castOptionKey(value), value.summonVariant ?? null, value.targets, value.allocations?.length ? value.allocations : null, value.focusId ?? null, value.materialId ?? null,
        Boolean(value.consumeOptionalMaterial), (value.materialParts ?? []).map(part => [part.index, part.itemId ?? null, Boolean(part.attested)]),
        value.createdMaterial ? [value.createdMaterial.objectId,value.createdMaterial.objectRevision,
          value.createdMaterial.partIndex ?? null,value.createdMaterial.attested] : null,
        (['voice', 'hands', 'material', 'ritualTime', 'tableTurn', 'wildShape', 'occupiedByWeaponOrShield', 'toolProficiency', 'ownFocusWork',
          'castingTime', 'armorTraining', 'sequenceComplete', 'noCastingAbility', 'trackedCreaturePresent'] as const)
          .map(key => Boolean(value.attestations[key])),
        value.metamagic.map(referenceKey), value.metaChoices?.targetIndices ?? [],
        value.metaChoices?.fromDamage ?? null, value.metaChoices?.toDamage ?? null,
        value.turnPool ?? null, value.recordedAction ?? null, value.reactionId ?? null, value.exceptionReason ?? null]);
    return normalize(stored) === normalize(chosen);
  }

  async function send(operation: CastOperation, revision: number, current: HitPointContext | null = options ?? runtime) {
    if (!current) throw new Error('Missing casting context');
    const context = {...current, revision};
    const identity = JSON.stringify([revision, context.sessionId, context.membershipEpoch, operation]);
    const id = commandIds.get(identity) ?? newCommandId();
    commandIds.set(identity, id);
    return castCommand(campaignId, characterId, context, operation, id);
  }

  async function store(action: 'prepare' | 'confirm' | 'announce' | 'beginLongCast') {
    const context = options;
    const current = preview;
    const chosen = selection;
    if (busy || !context || !current || !chosen || !context.canCast || !createdReady
      || action === 'announce' && chosen.createdMaterial) return;
    if (action === 'beginLongCast') {
      if (missingAllocation || !current.longCasting?.canBegin
        || (current.longCasting.replacesConcentration && !longReplacementConfirmed)) return;
    } else if (action !== 'prepare' && (missingAllocation || !castingCheckReady || !current.ready
      || (current.replacesConcentration && !replaceConcentration))) return;
    if (action === 'confirm' && current.spellIdentification && !contactThroughout) return;
    busy = true;
    error = '';
    try {
      const previous = record?.status === 'prepared' ? record : undefined;
      let saved = previous;
      if (previous && (draftNeedsRefresh || !sameSelection(previous.selection, chosen) || previous.preview.revision !== current.revision)) {
        await send({kind: 'cancel', intentId: previous.id, intentRevision: previous.intentRevision}, current.revision);
        record = undefined;
        saved = undefined;
        draftNeedsRefresh = false;
      }
      if (!saved) {
        const receipt = await send({kind: 'prepare', selection: chosen,
          expectedTurn: current.expectedTurn, expectedConcentrationId: current.concentrationId}, current.revision);
        saved = {
          id: receipt.intentId, intentRevision: receipt.intentRevision, characterId, characterName: '',
          status: 'prepared', selection: chosen, preview: current, result: null,
        };
        record = saved;
      }
      if (action === 'prepare') {
        onCommitted();
        onExit();
        return;
      }
      const step = {intentId: saved.id, intentRevision: saved.intentRevision};
      const receipt = await send(action === 'beginLongCast'
        ? {kind: action, ...step, replaceConcentration: longReplacementConfirmed}
        : {kind: action, ...step, replaceConcentration, castingDie: current.castingCheck ? castingDie : undefined,
          contactThroughout: action === 'confirm' && current.spellIdentification ? contactThroughout : undefined}, current.revision);
      record = {...saved, intentRevision: receipt.intentRevision, status: receipt.status, preview: current};
      if (receipt.status !== 'confirmed') contactThroughout = false;
      onCommitted();
      if (receipt.status === 'confirmed' && current.spellIdentification) {
        const updated = await readMagicSheet(campaignId, characterId)
          .then(view => view.casts.find(cast => cast.id === receipt.intentId)).catch(() => undefined);
        if (updated?.intentRevision === receipt.intentRevision) record = updated;
      }
      await tick();
      focusedHeading?.focus({preventScroll: true});
    } catch (cause) {
      error = detail(cause, 'L’operazione non è stata completata. Riprova.');
      if (cause instanceof ApiError && cause.status === 409) {
        draftNeedsRefresh = true;
        reload += 1;
      }
    } finally {
      busy = false;
    }
  }

  $effect(() => {
    const current = record;
    const context = options;
    recordedFinalAction = undefined;
    if ((current?.status !== 'delayed' && current?.status !== 'casting') || !context?.expectedTurn) return;
    const ctl = new AbortController();
    void previewCast(campaignId, characterId, current.selection, ctl.signal).then(result => {
      if (!ctl.signal.aborted) recordedFinalAction = result.payment?.recorded ?? undefined;
    }).catch(() => { /* The server can still validate a fresh action. */ });
    return () => ctl.abort();
  });

  async function finishCasting(abandon: boolean) {
    const current = record;
    const context = options ?? runtime;
    if (busy || !context || (current?.status !== 'delayed' && current?.status !== 'casting')
      || !abandon && current.status === 'casting' && !createdReady) return;
    busy = true;
    error = '';
    try {
      options = await readCastOptions(campaignId, characterId, spell);
      const finish = {intentId:current.id, intentRevision:current.intentRevision,
        abandon, recordedAction: abandon ? undefined : finalAction,
        contactThroughout: !abandon && current.preview.spellIdentification ? contactThroughout : undefined};
      const receipt = await send(current.status === 'casting' ? {kind:'finishLongCast', ...finish, elapsedAttested,
          createdMaterial: !abandon && canChooseCreatedMaterial ? createdOrigin : undefined}
        : {kind:'finishDelayed', ...finish, nextTurnAttested}, options.revision);
      record = {...current, status:receipt.status, intentRevision:receipt.intentRevision};
      onCommitted();
      const currentCast = await readMagicSheet(campaignId, characterId).then(view => view.casts.find(cast => cast.id === current.id))
        .catch(() => undefined);
      if (currentCast && currentCast.intentRevision >= receipt.intentRevision) record = currentCast;
    } catch (cause) {
      error = detail(cause, 'Impossibile aggiornare il lancio in corso.');
      if (cause instanceof ApiError && cause.status === 409) {
        try {
          const latest = (await readMagicSheet(campaignId, characterId)).casts.find(cast => cast.id === current.id);
          if (latest) record = latest;
        } catch { /* Continue showing the server conflict. */ }
      }
    } finally {
      busy = false;
    }
  }


  async function completeAnnounced() {
    const current = record;
    const context = options ?? runtime;
    if (busy || !context || current?.status !== 'announced') return;
    busy = true;
    error = '';
    try {
      const receipt = await send({kind: 'confirm', intentId: current.id, intentRevision: current.intentRevision,
        replaceConcentration: false, contactThroughout: current.preview.spellIdentification ? contactThroughout : undefined}, context.revision);
      record = {...current, status: receipt.status, intentRevision: receipt.intentRevision};
      onCommitted();
      if (current.preview.spellIdentification) {
        const updated = await readMagicSheet(campaignId, characterId)
          .then(view => view.casts.find(cast => cast.id === current.id)).catch(() => undefined);
        if (updated?.intentRevision === receipt.intentRevision) record = updated;
      }
    } catch (cause) {
      error = detail(cause, 'Impossibile chiudere la risoluzione.');
      if (cause instanceof ApiError && cause.status === 409) {
        try {
          const latest = (await readMagicSheet(campaignId, characterId)).casts.find(cast => cast.id === current.id);
          if (latest) record = latest;
        } catch { /* Continue showing the server conflict. */ }
      }
    } finally {
      busy = false;
    }
  }

  async function cancel() {
    if (busy) return;
    if (record?.status !== 'prepared' || !options) {
      onExit();
      return;
    }
    busy = true;
    error = '';
    try {
      await send({kind: 'cancel', intentId: record.id, intentRevision: record.intentRevision}, options.revision);
      onCommitted();
      onExit();
    } catch (cause) {
      error = detail(cause, 'Impossibile annullare la bozza.');
    } finally {
      busy = false;
    }
  }

  async function requestSavingThrow() {
    const current = record, context = options ?? runtime, index = saveTargetIndex;
    if (busy || !current || !context?.sessionId || index == null || !canRequestSavingThrow) return;
    busy = true;
    savingThrowReceiptError = '';
    try {
      await requestCastSavingThrow(campaignId, current, context, index, newCommandId());
      savingThrowReload++;
    } catch (cause) {
      if (cause instanceof ApiError && cause.status === 409) savingThrowReload++;
      error = detail(cause, 'Impossibile richiedere il tiro salvezza.');
    } finally {
      busy = false;
    }
  }

  async function report() {
    const previous = record;
    const context = options ?? runtime;
    const components = reportingComponents ? damageComponents : undefined;
    const linked = savingThrowReceipt;
    const total = reportingComponents ? components?.reduce((sum, part) => sum + part.total, 0) : linked?.total ?? result;
    if (busy || !previous || previous.status !== 'confirmed' || !context
      || (!reportingComponents && !validDice) || !validResult(total, previous.preview)) return;
    busy = true;
    error = '';
    try {
      const targetIndex = linked ? saveTargetIndex
        : reportingComponents || resultTarget === '' ? undefined : Number(resultTarget);
      const kind = activeResultKind;
      const firstIndependentDamage = kind === 'damage' && independentSavePending && !reportedDamage;
      const dice = !reportingComponents && mayRecordDice && includeDice ? rollDice.map(die => ({...die})) : undefined;
      const missed = dice && kind === 'attackTotal' ? attackMissed : undefined;
      const operation = {kind: 'report', intentId: previous.id, intentRevision: previous.intentRevision, total,
        targetIndex, resultKind: kind, finalResult: !moreResults && !firstIndependentDamage, dice, missed, damageComponents: components,
        saveReceipt: linked ? {rollId: linked.rollId, revision: linked.revision} : undefined} as const;
      const receipt = await send(operation, context.revision);
      const entry = {kind, total, targetIndex, dice, missed, linkedPhysicalSave: Boolean(linked)};
      const recorded = receipt.result ?? {...entry, entries: [...(previous.result?.entries ?? []), entry]};
      record = {...previous, status: receipt.status, intentRevision: receipt.intentRevision,
        result: recorded};
      result = undefined;
      if (components || firstIndependentDamage) { damageComponents = undefined; resultKind = ''; }
      includeDice = false; rollDice = []; attackMissed = false;
      onCommitted();
    } catch (cause) {
      if (linked && cause instanceof ApiError && cause.status === 409) savingThrowReload++;
      error = detail(cause, 'Impossibile comunicare il risultato.');
    } finally {
      busy = false;
    }
  }

  async function reroll(resultIndex: number, option: PostRollOption, dice: {index:number; value:number}[], finalResult: boolean) {
    const current = record;
    if (busy || !current || (current.status !== 'confirmed' && current.status !== 'resolved')) return;
    busy = true;
    error = '';
    try {
      options = await readCastOptions(campaignId, characterId, spell);
      const receipt = await send({kind:'reroll', intentId:current.id, intentRevision:current.intentRevision,
        resultIndex, metamagic:option.reference, replacements:dice, finalResult}, options.revision);
      const projected = await readMagicSheet(campaignId, characterId);
      record = projected.casts.find(cast => cast.id === current.id) ?? {
        ...current, intentRevision:receipt.intentRevision, status:receipt.status, result:receipt.result ?? current.result,
      };
      onCommitted();
    } catch (cause) {
      error = detail(cause, 'Impossibile registrare i valori dopo il nuovo tiro.');
    } finally {
      busy = false;
    }
  }

  async function settleMaterial() {
    const current = record;
    if (busy || !current || current.preview.deferredMaterial?.status !== 'pending') return;
    busy = true;
    error = '';
    try {
      const context = await readRuntime(campaignId, characterId, new AbortController().signal);
      const receipt = await send({kind:'settleMaterial', intentId:current.id, intentRevision:current.intentRevision, eventAttested:true},
        context.revision, context);
      record = {...current, intentRevision:receipt.intentRevision, status:receipt.status,
        preview:{...current.preview, deferredMaterial:{...current.preview.deferredMaterial, status:'settled'}}};
      onCommitted();
    } catch (cause) {
      error = detail(cause,'Impossibile registrare il consumo della componente.');
      if (cause instanceof ApiError && cause.status === 409) {
        const latest = await readMagicSheet(campaignId, characterId).then(view => view.casts.find(cast => cast.id === current.id))
          .catch(() => undefined);
        if (latest) record = latest;
      }
    } finally {
      busy = false;
    }
  }

  function validResult(total: number | undefined, current: CastPreview): total is number {
    const formula = current.option.formula;
    const [minimum, maximum] = rollBounds(activeResultKind === formula?.kind ? formula : null);
    return total != null && Number.isInteger(total) && total >= minimum && total <= maximum;
  }

  function currentlyEnough(row: CastOption) {
    if (row.remaining == null) return row.available ? '' : ' · Indisponibile';
    return row.available ? ` · ${row.remaining} ${row.remaining === 1 ? 'disponibile' : 'disponibili'}` : ' · Esaurito';
  }

  function updateMaterialPart(choice: MaterialPartSelection) {
    materialParts = [...materialParts.filter(row => row.index !== choice.index), choice]
      .filter(row => row.itemId || row.attested).sort((a,b) => a.index - b.index);
  }

  function focusMaterialChoice(event: Event) {
    component = (event.currentTarget as HTMLSelectElement).value;
    if (component) createdOrigin = undefined;
    attestations.material = false;
  }

  function chooseRequiredFocus(event: Event) {
    requiredFocusId = (event.currentTarget as HTMLSelectElement).value;
    attestations.toolProficiency = false;
    attestations.ownFocusWork = false;
  }

  function chooseWildShape(event: Event) {
    attestations.wildShape = (event.currentTarget as HTMLInputElement).checked;
    component = '';
    materialParts = [];
    requiredFocusId = '';
    consumeOptionalMaterial = false;
  }
</script>

{#if record && record.status !== 'prepared'}
  <div class="resolution">
    <h3 tabindex="-1" bind:this={focusedHeading}>{record.status === 'interrupted'
      ? record.preview.createdMaterial || record.preview.interruptionReason === 'createdMaterial' ? 'Lancio fallito' : 'Lancio interrotto'
      : record.status === 'announced' ? 'Lancio annunciato' : record.status === 'delayed' ? 'Lancio ritardato'
      : record.status === 'casting' ? 'Lancio in corso' : 'Lancio confermato'}</h3>
    {#if record.status !== 'casting'}<CastSummary preview={record.preview} {record} />{/if}
    {#if record.preview.spellIdentification && (record.status === 'casting' || record.status === 'announced' || record.status === 'delayed')}
      <label class="check"><input type="checkbox" bind:checked={contactThroughout} /> Confermo il contatto con il bersaglio per tutto il lancio.</label>
    {/if}
    {#if record.status === 'casting'}
      <p class="support">Mantieni la concentrazione e segui il tempo e le azioni richiesti al tavolo. Puoi riaprire questo lancio dal registro della sessione.</p>
      <label class="check"><input type="checkbox" bind:checked={elapsedAttested} /> Confermo di aver completato il tempo e le azioni richiesti mantenendo la concentrazione.</label>
      {#if canChooseCreatedMaterial}
        <CreatedMaterialPicker objects={creationObjects} parts={activeMaterial?.parts} selected={createdOrigin}
          onchange={chooseCreatedMaterial} />
      {/if}
      {#if recordedFinalAction}
        <label class="check"><input type="checkbox" checked={Boolean(finalAction)}
          onchange={event => { finalAction = event.currentTarget.checked ? recordedFinalAction : undefined; }} />
          Associa l’azione già registrata nel turno finale.</label>
      {/if}
      <div class="actions">
        <button type="button" class="shell-button" disabled={busy} onclick={() => finishCasting(true)}>Interrompi</button>
        <button type="button" class="shell-button shell-primary" disabled={busy || !elapsedAttested || !createdReady
          || (record.preview.spellIdentification && !contactThroughout)} onclick={() => finishCasting(false)}>Completa lancio</button>
      </div>
      <CastSummary preview={record.preview} {record} />
    {:else if record.status === 'announced'}
      <p class="support">Il costo è stato registrato. Completa il lancio quando il Dungeon Master ha risolto le eventuali reazioni.</p>
      <button type="button" class="shell-button shell-primary" disabled={busy || (record.preview.spellIdentification && !contactThroughout)} onclick={completeAnnounced}>Completa lancio</button>
    {:else if record.status === 'delayed'}
      <p class="support">Il costo iniziale è registrato. Completa con l’azione al prossimo turno oppure abbandona il lancio.</p>
      {#if !options?.expectedTurn}
        <label class="check"><input type="checkbox" bind:checked={nextTurnAttested} /> Il tavolo conferma che è iniziato il mio prossimo turno.</label>
      {:else if recordedFinalAction}
        <label class="check"><input type="checkbox" checked={Boolean(finalAction)}
          onchange={event => { finalAction = event.currentTarget.checked ? recordedFinalAction : undefined; }} />
          Associa l’azione registrata in questo turno.</label>
      {/if}
      <div class="actions">
        <button type="button" class="shell-button" disabled={busy} onclick={() => finishCasting(true)}>Abbandona</button>
        <button type="button" class="shell-button shell-primary" disabled={busy || (!options?.expectedTurn && !nextTurnAttested) || (record.preview.spellIdentification && !contactThroughout)}
          onclick={() => finishCasting(false)}>Completa lancio</button>
      </div>
    {:else if record.status === 'confirmed' && !record.preview.spellIdentification}
      {@const formula = record.preview.option.formula}
      {@const [minimum, maximum] = rollBounds(activeResultKind === formula?.kind ? formula : null)}
      <form class="cast-result" onsubmit={event => {event.preventDefault(); void report();}}>
        {#if reportingComponents}
          {#key record.id}<CastDamageFields profile={damageProfile} {busy} bind:results={damageComponents} />{/key}
        {:else}
        <div class="result-fields">
          {#if record.preview.targets.length > 1}
            <label>Bersaglio del risultato
              <select aria-label="Bersaglio del risultato" bind:value={resultTarget}>
                <option value="">Risultato del lancio</option>
                {#each record.preview.targets as target, index (index)}
                  <option value={String(index)}>{target.name}</option>
                {/each}
              </select>
            </label>
          {/if}
          {#if savingThrowReceipts.length}
            <label>Tiro salvezza già registrato
              <select bind:value={selectedSavingThrow}>
                <option value="">Trascrivi un totale</option>
                {#each savingThrowReceipts as receipt (receipt.rollId)}
                  <option value={receipt.rollId}>{receipt.label} · totale {receipt.total}</option>
                {/each}
              </select>
            </label>
          {/if}
          {#if canRequestSavingThrow}
            <button type="button" class="shell-button" disabled={busy} onclick={requestSavingThrow}>
              Richiedi tiro salvezza in RTDungeon
            </button>
          {:else if savingThrowPending}
            <p role="status">In attesa del tiro salvezza richiesto in RTDungeon.</p>
          {/if}
          {#if savingThrowReceiptError}<p class="campaign-problem" role="alert">{savingThrowReceiptError}</p>{/if}
          {#if !savingThrowReceipt}
            <label>Risultato del tiro fisico
              <input type="number" step="1" min={minimum} max={maximum} bind:value={result} />
            </label>
          {/if}
        </div>
        {/if}
        <details class="cast-window">
          <summary>Tipo di risultato e altre comunicazioni</summary>
          <label>Tipo di risultato
            <select aria-label="Tipo di risultato" bind:value={resultKind}
              onchange={() => { includeDice = false; rollDice = []; attackMissed = false; damageComponents = undefined; }}>
              <option value="">{defaultResultKind === 'quantity' ? 'Risultato fisico' : resultKinds[defaultResultKind]}</option>
              {#each Object.entries(resultKinds) as [kind, caption] (kind)}
                {#if defaultResultKind !== kind && (!sharedDamageReported || kind !== 'damage')}<option value={kind}>{caption}</option>{/if}
              {/each}
            </select>
          </label>
          <label class="check"><input type="checkbox" bind:checked={moreResults} /> Tieni aperta la risoluzione per altri risultati.</label>
        </details>
        {#if mayRecordDice && !reportingComponents}
          <PhysicalDice sides={activeResultKind === 'attackTotal' ? 20 : formula?.sides ?? 6}
            bind:dice={rollDice} bind:enabled={includeDice} bind:missed={attackMissed} mayMiss={activeResultKind === 'attackTotal'} {busy} />
        {/if}
        <button type="submit" class="shell-button shell-primary" disabled={busy || (reportingComponents
          ? !damageComponents : !validDice || !validResult(savingThrowReceipt?.total ?? result, record.preview))}>
          {savingThrowReceipt ? 'Collega tiro salvezza' : 'Comunica al Dungeon Master'}</button>
      </form>
    {/if}
    {#if record.result?.entries?.length && postRollOptions.length}
      <MetamagicReroll entries={record.result.entries} options={postRollOptions} {busy} onApply={reroll} />
    {/if}
    {#if (record.status === 'confirmed' || record.status === 'resolved') && record.preview.deferredMaterial?.status === 'pending'}
      {@const deferred = record.preview.deferredMaterial}
      <details class="cast-window">
        <summary>Registra il consumo differito</summary>
        <p>La componente si consuma {materialTiming[deferred.timing]}. Registra il consumo quando si verifica l’evento al tavolo.</p>
        <button type="button" class="shell-button" disabled={busy} onclick={settleMaterial}>
          {deferred.timing === 'effectEnd' ? 'Conferma la fine dell’effetto' : 'Conferma l’utilizzo della componente'}
        </button>
      </details>
    {/if}
    {#if error}<p class="campaign-problem" role="alert">{error}</p>{/if}
    <div class="actions"><button type="button" class="shell-button" disabled={busy} onclick={onExit}>Torna alla scheda</button></div>
  </div>
{:else}
  <div class="cast-workspace" aria-busy={busy || loading}>
    <div class="cast-body">
      <h3 tabindex="-1" bind:this={focusedHeading}>Prepara il lancio</h3>
    {#if loading && !options}
      <p class="support" role="status">Lettura delle fonti di lancio…</p>
    {:else if options && chosen}
      <fieldset disabled={busy || !options.canCast}>
        {#if sourceRows.length > 1}
          <label>Fonte
            <select aria-label="Fonte di lancio" value={source} onchange={event => selectSource(event.currentTarget.value)}>
              {#each sourceRows as row (castSourceKey(row))}
                <option value={castSourceKey(row)}>{[row.sourceName, row.grantChoiceId && row.ability ? spellAbility(row.ability) : ''].filter(Boolean).join(' · ')}</option>
              {/each}
            </select>
          </label>
        {/if}
        {#if rows.length > 1}
          <label>Modalità e livello
            <select aria-label="Modalità e livello" value={option} onchange={event => selectMode(event.currentTarget.value)}>
              {#each rows as row (castOptionKey(row))}
                <option value={castOptionKey(row)}>{castOptionLabel(row)}{hasAlternativeTimes ? ` · ${castTime(row.castingTime)}` : ''}{currentlyEnough(row)}</option>
              {/each}
            </select>
          </label>
        {/if}
        {#if damageUpcast}
          <label>Componente con {damageUpcast.additionalDice} {damageUpcast.additionalDice === 1 ? 'dado aggiuntivo' : 'dadi aggiuntivi'}
            <select bind:value={damageScalingComponent}>
              <option value={undefined}>Scegli la componente</option>
              {#each damageUpcast.components as index (index)}
                <option value={index}>{chosen.damageProfile?.[index].types.map(type => damageTypes[type]).join(' / ')}</option>
              {/each}
            </select>
          </label>
        {/if}
        {#if options?.summonVariants}
          {#if options.summonVariants.length}
            <label>Variante evocata
              <select bind:value={summonVariant}>
                <option value={undefined}>Scegli una variante</option>
                {#each options.summonVariants as variant (variant.id)}
                  <option value={variant.id}>{variant.name}</option>
                {/each}
              </select>
            </label>
          {:else}
            <p class="support">Nessuna variante disponibile per questa fonte.</p>
          {/if}
        {/if}
        {#if chosen.mode === 'dmException'}
          <label>Motivazione dell’uso gratuito
            <input type="text" maxlength="300" bind:value={exceptionReason} />
          </label>
        {/if}
        {#if fixedSelfTarget}
          <p class="support">Bersaglio · <strong>Te stesso</strong></p>
        {:else}
          <label><span>{identifyTarget ? 'Oggetto o creatura da toccare' : limitedTarget ? 'Creatura bersaglio' : perRecipientMaterial ? 'Bersagli aggiuntivi' : 'Bersagli'}
            {#if !limitedTarget && !identifyTarget}<span class="optional">(facoltativi)</span>{/if}</span>
            <select aria-label="Bersagli" bind:this={targetControl} value={targetSelector} onchange={event => changeTarget(event.currentTarget.value)}>
              <option value="">{identifyTarget ? 'Scegli un bersaglio' : limitedTarget ? 'Scegli una creatura' : 'Seleziona o descrivi'}</option>
              {#if !limitedTarget && !perRecipientMaterial}<option value="self">Sé stesso</option>{/if}
              {#each targetRows as target (target.kind + target.id)}
                <option value={target.kind + '/' + target.id}>{targetLabel(target)}</option>
              {/each}
              {#if !limitedTarget && !identifyTarget}<option value="description">Descrivi un bersaglio</option>{/if}
              {#if !limitedTarget && !identifyTarget && !perRecipientMaterial}<option value="area">Descrivi un punto o un’area</option>{/if}
            </select>
          </label>
          {#if perRecipientMaterial}<p class="support">Il lanciatore è già incluso fra i destinatari.</p>{/if}
          {#if trackedTarget}
            <label class="check"><input type="checkbox" bind:checked={attestations.trackedCreaturePresent} /> Confermo che questa creatura è presente nella scena.</label>
          {/if}
          {#if !limitedTarget && (targetSelector === 'description' || targetSelector === 'area')}
            <label>{targetSelector === 'area' ? 'Punto o area' : 'Bersaglio descritto'}
              <input type="text" maxlength="500" bind:value={described} placeholder={targetSelector === 'area' ? 'Per esempio, davanti al portone' : 'Per esempio, l’alleata sulla soglia'} />
            </label>
          {/if}
          {#if !limitedTarget && (targetSelector === 'description' || targetSelector === 'area') && described.trim()}
            {@const candidate = {kind:targetSelector, text:described.trim()} as CastTarget}
            <button type="button" class="shell-button shell-plain target-add"
              onclick={() => {
                if (!markedTargets.some(target => targetIdentity(target) === targetIdentity(candidate))) markedTargets = [...markedTargets, candidate];
                targetSelector = ''; described = '';
                void tick().then(() => targetControl?.focus({preventScroll:true}));
              }}>Aggiungi un altro bersaglio</button>
          {/if}
          {#if markedTargets.length}
            <ul class="target-list" aria-label="Bersagli aggiunti">
              {#each markedTargets as target, index (targetCaption(target) + index)}
                <li><button type="button" class="shell-button shell-plain" aria-label={'Rimuovi ' + targetCaption(target)}
                  onclick={() => markedTargets = markedTargets.filter((_, position) => position !== index)}>{targetCaption(target)} <Icon name="x" size={14} /></button></li>
              {/each}
            </ul>
          {/if}
          {#if targets}
            <p class="support">{targets.kind === 'projectiles' ? 'Proiettili' : 'Destinatari massimi'} · {targets.maximum}</p>
            {#if targets.kind === 'projectiles' && selectedTargets.length}
              <label class="check"><input type="checkbox" bind:checked={distribute} /> Assegna i proiettili ai bersagli</label>
              {#if distribute}
                <div class="result-fields">
                  {#each selectedTargets as target, index (targetIdentity(target) + index)}
                    <label>{targetCaption(target)}
                      <input type="number" min="1" max={targets.maximum} step="1" bind:value={allocations[targetIdentity(target)]} />
                    </label>
                  {/each}
                </div>
                {#if missingAllocation}<p class="support" role="status">Assegna in totale {targets.maximum} proiettili.</p>{/if}
              {/if}
            {/if}
          {/if}
        {/if}
        {#if metamagicOptions.length}
          <label><span>Metamagia <span class="optional">facoltativo</span></span>
            <select aria-label="Metamagia" bind:value={metamagic} onchange={() => {
              component = ''; materialParts = []; createdOrigin = undefined; recordedAction = undefined; turnPool = undefined;
              chosenMetaTargets = []; fromDamage = ''; toDamage = ''; damageScalingComponent = undefined;
            }}>
              <option value="">Nessuna</option>
              {#each metamagicOptions as row (referenceKey(row.reference))}
                <option value={referenceKey(row.reference)} disabled={row.points > row.current}>{row.name} · {magicPoints(row.points)}</option>
              {/each}
            </select>
          </label>
        {/if}
        {#if metaTargetLimit > 0}
          <section class="attestations" aria-label="Bersagli della metamagia">
            <h4>Bersagli di {meta?.name}</h4>
            {#each selectedTargets.filter(target => target.kind !== 'area') as target, index (targetIdentity(target) + index)}
              {@const key = targetIdentity(target)}
              <label class="check">
                <input type="checkbox" checked={chosenMetaTargets.includes(key)}
                  disabled={!chosenMetaTargets.includes(key) && metaTargetIndices.length >= metaTargetLimit}
                  onchange={event => {
                    chosenMetaTargets = event.currentTarget.checked ? [...chosenMetaTargets,key] :
                      chosenMetaTargets.filter(target => target !== key);
                  }} />
                {targetCaption(target)}
              </label>
            {:else}<p class="support">Aggiungi i destinatari del lancio prima di scegliere i bersagli della metamagia.</p>{/each}
          </section>
        {:else if meta?.kind === 'transmuted'}
          <div class="result-fields">
            {#if eligibleDamage.length > 1}
              <label>Tipo di danno da sostituire
                <select aria-label="Tipo di danno da sostituire" value={damageOrigin}
                  onchange={event => { fromDamage = event.currentTarget.value; if (toDamage === fromDamage) toDamage = ''; }}>
                  {#each eligibleDamage as type (type)}<option value={type}>{damageTypes[type]}</option>{/each}
                </select>
              </label>
            {/if}
            <label>Nuovo tipo di danno
              <select aria-label="Nuovo tipo di danno" bind:value={toDamage}>
                <option value="">Scegli un tipo</option>
                {#each elements.filter(type => type !== damageOrigin) as type (type)}<option value={type}>{damageTypes[type]}</option>{/each}
              </select>
            </label>
          </div>
        {/if}
        {#if castingTerms(components ?? {}) || canWildShape || chosen.mode === 'ritual' || movement === 'reaction'
          || attestCastingTime || attestArmorTraining || attestNoCastingAbility}
          <section class="attestations" aria-label="Requisiti al tavolo">
            <h4>Requisiti al tavolo{#if castingTerms(components ?? {})}<small>{castingTerms(components ?? {})}</small>{/if}</h4>
            {#if components?.verbal}
              <label class="check"><input type="checkbox" bind:checked={attestations.voice} /> Posso usare la voce.</label>
            {/if}
            {#if components?.somatic || material}
              <label class="check"><input type="checkbox" bind:checked={attestations.hands} /> Posso usare le mani come richiesto.</label>
            {/if}
            {#if occupiedHands}
              <label class="check"><input type="checkbox" bind:checked={attestations.occupiedByWeaponOrShield} /> Uso la capacità acquisita per gestire le componenti somatiche con arma o scudo in mano.</label>
            {/if}
            {#if attestArmorTraining}
              <label class="check"><input type="checkbox" bind:checked={attestations.armorTraining} /> Confermo l’addestramento richiesto per l’equipaggiamento che sto usando.</label>
            {/if}
            {#if attestNoCastingAbility}
              <label class="check"><input type="checkbox" bind:checked={attestations.noCastingAbility} />
                Confermo l’assenza di una caratteristica di lancio.</label>
            {/if}
            {#if canWildShape}
              <label class="check"><input type="checkbox" checked={attestations.wildShape ?? false} onchange={chooseWildShape} /> Lancio in Forma Selvatica.</label>
            {/if}
            {#if requiredFocus}
              {#if requiredFocuses.length}
                <label>Strumento di lancio
                  <select value={requiredFocusId} onchange={chooseRequiredFocus}>
                    <option value="">Scegli uno strumento equipaggiato</option>
                    {#each requiredFocuses as item (item.id)}<option value={item.id}>{item.name}</option>{/each}
                  </select>
                </label>
              {:else}
                <p class="support">Equipaggia uno strumento adatto a questa fonte per proseguire.</p>
              {/if}
              {#if selectedFocus?.proof === 'toolProficiency'}
                <label class="check"><input type="checkbox" bind:checked={attestations.toolProficiency} /> Confermo la competenza con lo strumento impugnato.</label>
              {:else if selectedFocus?.proof === 'ownFocusWork'}
                <label class="check"><input type="checkbox" bind:checked={attestations.ownFocusWork} /> Confermo che l’oggetto proviene dalla mia capacità acquisita.</label>
              {/if}
            {/if}
            {#if material?.optionalConsumption}
              <label class="check"><input type="checkbox" bind:checked={consumeOptionalMaterial} onchange={() => {
                if (component.startsWith('focus/')) component = '';
                attestations.material = false;
              }} />
                {material.consumptionTiming === 'effectEnd' ? 'Consuma la componente quando termina l’effetto.' : 'Consuma la componente.'}</label>
            {/if}
            {#if canChooseCreatedMaterial}
              <CreatedMaterialPicker objects={creationObjects} parts={material?.parts} selected={createdOrigin}
                onchange={chooseCreatedMaterial} />
            {/if}
            {#if material?.parts?.length}
              <CastMaterialParts parts={material.parts} items={options.materialPartItems ?? []} selected={materialParts}
                breakdown={readingPreview ? [] : preview?.materialBreakdown ?? []} recipients={materialRecipients}
                createdPart={createdOrigin?.partIndex}
                onchange={updateMaterialPart} />
            {:else if material && requiresMaterial && !createdOrigin}
              {#if material.description}<p class="material-name">{material.description}</p>{/if}
              {#if material.cost}<p class="support">Valore richiesto · {formatCoins({[material.cost.currency]: material.cost.amount})}</p>{/if}
              {#if material.consumptionTiming}<p class="support">Consumo · {materialTiming[material.consumptionTiming]}</p>{/if}
              {#if compatibleFocuses.length || materials.length}
                <label>{requiredFocus ? 'Componente materiale' : 'Componente o focus'}
                  <select aria-label={requiredFocus ? 'Componente materiale' : 'Componente o focus'} value={component} onchange={focusMaterialChoice}>
                    <option value="">{options.requiresInventoryMaterial ? 'Scegli dall’inventario' : 'Attestazione al tavolo'}</option>
                    {#each compatibleFocuses as item (item.id)}<option value={'focus/' + item.id}>Focus · {item.name}</option>{/each}
                    {#each materials as item (item.id)}
                      <option value={'material/' + item.id} disabled={item.meetsValue === false}>{item.name} · {item.quantity}{item.meetsValue === false ? ' · Valore insufficiente' : ''}</option>
                    {/each}
                  </select>
                </label>
              {/if}
              {#if !component && options.requiresInventoryMaterial}
                <p class="support">{materials.length ? 'Seleziona la componente richiesta dall’inventario o un focus compatibile.' : 'La componente richiesta deve essere presente nell’inventario.'}</p>
              {:else if !component}
                <label class="check"><input type="checkbox" bind:checked={attestations.material} />
                  Confermo disponibilità, valore ed eventuale consumo della componente al tavolo.</label>
              {:else if material.cost && selectedMaterial && selectedMaterial.meetsValue == null}
                <label class="check"><input type="checkbox" bind:checked={attestations.material} /> Confermo che la componente raggiunge il valore richiesto.</label>
              {/if}
            {/if}
            {#if material?.consumptionTiming === 'sequenceCompletion'}
              <label class="check"><input type="checkbox" bind:checked={attestations.sequenceComplete} /> Questo lancio conclude la sequenza e consuma il materiale.</label>
            {/if}
            {#if chosen.mode === 'ritual'}
              <p class="support">Tempo di lancio · {castingTimeLabel}</p>
              <label class="check"><input type="checkbox" bind:checked={attestations.ritualTime} /> Confermo il tempo richiesto per il rituale.</label>
            {:else if attestCastingTime}
              <p class="support">Tempo di lancio · {castingTimeLabel}</p>
              <label class="check"><input type="checkbox" bind:checked={attestations.castingTime} /> Confermo che è trascorso il tempo di lancio richiesto.</label>
            {/if}
            {#if movement === 'reaction' && !reactionId}
              {#if activeOption?.castingTime.trigger}<p class="support">{activeOption.castingTime.trigger}</p>{/if}
              <label class="check"><input type="checkbox" bind:checked={attestations.tableTurn} /> Il tavolo conferma l’evento e la disponibilità della reazione.</label>
            {/if}
          </section>
        {/if}
        {#if preview?.payment?.recorded}
          <label class="check"><input type="checkbox" checked={Boolean(recordedAction)}
            onchange={event => { recordedAction = event.currentTarget.checked ? preview?.payment?.recorded ?? undefined : undefined; }} />
            Associa l’azione già registrata a questo lancio.</label>
        {/if}
        {#if options.expectedTurn && actionPayment && runtime}
          <details bind:open={advanced}>
            <summary>Disponibilità del turno</summary>
            <label>Disponibilità da usare
              <select aria-label="Disponibilità da usare" value={turnPool ?? ''} onchange={event => { turnPool = event.currentTarget.value || undefined; recordedAction = undefined; }}>
                <option value="">Azione</option>
                <option value="actionSurge">Azione supplementare, se consentita</option>
              </select>
            </label>
          </details>
        {/if}
      </fieldset>
      {#if readingPreview}<p class="support preview-state" role="status">Aggiornamento dell’anteprima…</p>{/if}
      {#if preview}
        <div class:updating={readingPreview} aria-busy={readingPreview}><CastSummary {preview} presentation="details" /></div>
        {#if castingCheck}
          <label>Tiro fisico per il lancio · d{castingCheck.sides}
            <input type="number" step="1" min="1" max={castingCheck.sides} inputmode="numeric" bind:value={castingDie} />
            <small>{castingCheck.outcome === 'delay' ? 'L’effetto può ritardare il lancio.' : 'L’effetto può far fallire il lancio.'}</small>
          </label>
        {/if}
        {#if mightReplaceConcentration}
          <div class="concentration-warning">
            {#if concentrationName}<p>Concentrazione attiva · <strong>{concentrationName}</strong></p>{/if}
            <label class="check"><input type="checkbox" bind:checked={replaceConcentration} />
              <span>{preview.replacesConcentration ? 'Confermo che il nuovo lancio terminerà la concentrazione attuale.'
                : 'Confermo che un lancio ritardato terminerà la concentrazione attuale.'}</span></label>
          </div>
        {/if}
        {#if preview.missing.length}
          <ul class="requirements" aria-label="Da completare" aria-live="polite">
            {#each preview.missing as reason (reason)}<li>{reason}</li>{/each}
          </ul>
        {/if}
      {/if}
      {#if preview?.spellIdentification && preview.ready}
        <label class="check"><input type="checkbox" bind:checked={contactThroughout} /> Confermo il contatto con il bersaglio per tutto il lancio.</label>
      {/if}
      {#if previewError}<p class="campaign-problem" role="alert">{previewError}</p>{/if}
      {#if !options.canCast}<p class="support">Il lancio richiede il permesso di utilizzare le capacità della scheda.</p>{/if}
      {#if preview?.longCasting}
        <details class="cast-window">
          <summary>Registra il lancio dall’inizio</summary>
          <p>All’inizio prendi la concentrazione. Le risorse del lancio si consumano quando lo completi.</p>
          {#if preview.longCasting.replacesConcentration && !mightReplaceConcentration}
            <label class="check"><input type="checkbox" bind:checked={replaceForLongCast} /> Confermo che iniziare il lancio terminerà la concentrazione attuale.</label>
          {/if}
          <button type="button" class="shell-button" disabled={busy || readingPreview || !options.canCast || missingAllocation || !createdReady
            || !preview.longCasting.canBegin || (preview.longCasting.replacesConcentration && !longReplacementConfirmed)}
            onclick={() => store('beginLongCast')}>Inizia e registra</button>
        </details>
      {/if}
      {#if options.sessionId && !reactionId && movement !== 'reaction' && !createdOrigin}
        <details class="cast-window">
          <summary>Finestra per una reazione</summary>
          <p>Annunciare il lancio impegna il costo e permette al Dungeon Master di aprire un intervento pertinente.</p>
          <button type="button" class="shell-button" disabled={busy || readingPreview || !preview?.ready || !castingCheckReady || missingAllocation || !options.canCast
            || (preview.replacesConcentration && !replaceConcentration)} onclick={() => store('announce')}>Annuncia il lancio</button>
        </details>
      {/if}
    {:else if options}
      <p class="support">Nessuna modalità di lancio disponibile dalle fonti acquisite.</p>
      <button type="button" class="shell-button" onclick={onExit}>Torna alla descrizione</button>
    {/if}
    {#if error}
      <p class="campaign-problem" role="alert">{error}</p>
      {#if !options}<button type="button" class="shell-button" onclick={() => { error = ''; reload += 1; }}>Riprova</button>{/if}
    {/if}
    </div>
    {#if options && chosen}
      <footer class="cast-footer">
        {#if preview}
          <div class:updating={readingPreview} aria-busy={readingPreview}><CastSummary {preview} presentation="cost" /></div>
        {/if}
        <div class="actions">
          <button type="button" class="shell-button" disabled={busy} onclick={cancel}>Annulla</button>
          {#if !reactionId}
            <button type="button" class="shell-button shell-plain" disabled={busy || readingPreview || !preview || !options.canCast || !createdReady}
              onclick={() => store('prepare')}>Salva bozza</button>
          {/if}
          <button type="button" class="shell-button shell-primary"
            disabled={busy || readingPreview || !preview?.ready || !castingCheckReady || missingAllocation || !options.canCast || !createdReady || (preview.replacesConcentration && !replaceConcentration) || (preview.spellIdentification && !contactThroughout)}
            onclick={() => store('confirm')}>Conferma lancio</button>
        </div>
      </footer>
    {/if}
  </div>
{/if}
<style>
  .cast-workspace{display:flex;flex-direction:column;min-block-size:0}
  .cast-body,.resolution{display:grid;align-content:start;gap:.9rem;min-block-size:0;overflow:auto;overscroll-behavior:contain}
  .cast-body{flex:1 1 auto;padding:.15rem .25rem .55rem;scroll-padding-block:.4rem}
  .cast-footer{display:grid;gap:.55rem;padding-block-start:.6rem;border-block-start:1px solid var(--border);flex:none}
  h3{margin:0;font:1.26rem/1.16 var(--heading)}
  h3:focus{outline:none}
  fieldset{margin:0;padding:0;border:0;min-inline-size:0;display:grid;gap:.75rem}
  label:not(.check, .concentration-warning){display:grid;gap:.25rem;font-weight:600;font-size:var(--label-size)}
  select,input[type="text"],input[type="number"]{font:inherit;color:var(--ink);background:var(--bg);border:1px solid var(--border-strong);border-radius:var(--radius-control);padding:.46rem .6rem;min-height:var(--control-min);width:100%;min-width:0}
  .optional{display:inline;color:var(--muted);font-size:var(--caption-size);font-weight:400}
  .target-list{list-style:none;padding:0;margin:0;display:flex;gap:.35rem;flex-wrap:wrap}
  .target-list .shell-button{display:flex;align-items:center;gap:.3rem;min-height:2rem;padding:.3rem .5rem;background:var(--raised)}
  .attestations{padding:.62rem .72rem;display:grid;gap:.52rem;border:1px solid var(--border);border-radius:var(--radius-control)}
  h4{margin:0;display:flex;justify-content:space-between;gap:.5rem;font:1.05rem/1.2 var(--heading)}
  h4 small{font:.83rem var(--sans);color:var(--muted)}
  .check{display:flex;align-items:flex-start;gap:.48rem;font-size:var(--label-size);line-height:1.45}
  input[type="checkbox"]{margin:.16rem 0 0;min-inline-size:1rem;block-size:1rem;accent-color:var(--accent)}
  .concentration-warning p{margin:0 0 .34rem;font-size:var(--label-size)}
  .concentration-warning{padding:.6rem .72rem;border-inline-start:2px solid var(--concentration);background:var(--raised)}
  .material-name,.support,.campaign-problem{margin:0}
  .preview-state{font-size:var(--caption-size)}
  .updating{opacity:.68}
  summary{cursor:pointer;color:var(--accent);font-size:var(--label-size)}
  details label{margin-block-start:.5rem}
  .cast-window p{margin:.5rem 0;color:var(--muted);font-size:var(--caption-size)}
  .requirements{padding-inline-start:1.2rem;margin:0;color:var(--warning);font-size:var(--caption-size)}
  .actions{display:flex;justify-content:end;align-items:end;gap:.52rem;flex-wrap:wrap}
  .cast-result{display:grid;gap:.62rem}
  .cast-result > button{justify-self:end}
  .result-fields{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(10rem,100%),1fr));gap:.5rem}
  .target-add{justify-self:start}
  .actions button,.cast-result button{min-block-size:var(--control-min)}
  @media(max-width:27rem){
    .cast-body,.resolution{gap:.65rem}
    .cast-footer .actions{display:grid;grid-template-columns:repeat(auto-fit,minmax(5rem,auto));gap:.3rem;justify-content:stretch}
    .cast-footer .actions button{padding-inline:.4rem;font-size:var(--caption-size)}
  }
</style>
