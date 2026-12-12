<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { builderError, readBuilderCatalog, referenceKey, type CatalogOption, type EntryRef } from '../../builder/api';
  import { latestRequest } from '../../campaigns/view';
  import { readEntry } from '../../catalog/api';
  import type { ConcentrationTarget, DeclaredEffectModifier, EffectInput, ExhaustionSource, ReductionProfile, RuntimeEffect } from '../effects-api';
  import { damageTypeKeys, damageTypes, type DamageType } from '../hp-model';
  import { describeEffectModifier, effectModifierLabels, reductionAmountBounds, reductionRestoration, reductionTargets, validReductionAmount } from './effect-model';

  let {campaignId, initial, busy, onapply, oncancel, nameSuggestion, showHeading = true, canSubmit = true, concentrationTargets = [], exhaustionSources = [], activeEffects = []}: {
    campaignId: string; initial?: RuntimeEffect; busy: boolean;
    nameSuggestion?: string; showHeading?: boolean; canSubmit?: boolean;
    concentrationTargets?: ConcentrationTarget[]; exhaustionSources?: ExhaustionSource[];
    activeEffects?: RuntimeEffect[];
    onapply: (input: EffectInput) => void; oncancel: () => void;
  } = $props();
  const original = untrack(() => initial);
  let name = $state(original?.name ?? '');
  let description = $state(original?.description ?? '');
  let concentration = $state(original?.concentration ?? false);
  let link = $state(original?.concentrationId ?? '');
  let exhaustionLevel = $state<number | undefined>(original?.exhaustionLevel ?? 1);
  let modifiers = $state<DeclaredEffectModifier[]>([...(original?.declaredModifiers ?? [])]);
  let sourceMode = $state<'custom' | 'catalog'>(original?.reference ? 'catalog' : 'custom');
  let reference = $state<EntryRef | undefined>(original?.reference ?? undefined);
  let areaSourceKey = $state('');
  let reduction = $state<{source: string; profile: ReductionProfile}>();
  const reductionProfile = $derived(sourceMode === 'catalog' && reference && reduction?.source === referenceKey(reference) ? reduction?.profile : undefined);
  const sameReductionSource = $derived(sourceMode === 'catalog' && reference != null && original?.reference != null
    && referenceKey(reference) === referenceKey(original.reference));
  function correctionProfile(stored?: ReductionProfile) {
    return sameReductionSource ? stored ?? reductionProfile : reductionProfile;
  }
  const causeCandidates = $derived(activeEffects.filter(effect => effect.reference?.entryId === reductionProfile?.blockingEffect?.target
    && effect.reference != null && effect.condition === reductionProfile?.blockingCondition));
  let causeEffectId = $state(original?.declaredModifiers.find(modifier => modifier.kind === 'restReduction')?.causeEffectId ?? '');
  let wholeTargetInside = $state(original?.wholeTargetInside ?? false);
  const supportsAreaAttestation = $derived(sourceMode === 'catalog' && reference != null
    && (areaSourceKey === referenceKey(reference) || (original?.wholeTargetInside !== undefined && original.reference
      && referenceKey(original.reference) === referenceKey(reference))));
  const exhaustionEdition = $derived.by(() => {
    if (sourceMode !== 'catalog' || !reference) return undefined;
    const id = referenceKey(reference);
    return exhaustionSources.find(source => referenceKey(source.reference) === id)?.edition
      ?? (original?.reference && referenceKey(original.reference) === id ? original.edition : undefined);
  });
  const validExhaustion = $derived(!exhaustionEdition || (Number.isInteger(exhaustionLevel) && exhaustionLevel! >= 1 && exhaustionLevel! <= 6));
  let sourceLabel = $state(original?.name ?? '');
  let sourceKind = $state('spell');
  let query = $state('');
  let options = $state<CatalogOption[]>([]);
  let offset = $state<number | null>(null);
  let searchError = $state('');
  let searching = $state(false);
  let searchAttempt = $state(0);
  const sourceRequests = latestRequest();
  const kinds = {spell: 'Incantesimo', condition: 'Condizione', effect: 'Effetto', feat: 'Talento', feature: 'Privilegio', trait: 'Tratto'};
  let modifierKind = $state<DeclaredEffectModifier['kind']>('armorClass');
  let amount = $state<number | undefined>(1);
  let damageType = $state<Exclude<DamageType, 'generic'> | ''>('');
  let adding = $state(false);
  let heading = $state<HTMLHeadingElement>();
  const uid = $props.id();
  let editedName = false;
  $effect(() => { if (nameSuggestion && !editedName && !original) name = nameSuggestion; });
  const numeric = $derived(modifierKind === 'armorClass' || modifierKind === 'initiative' || modifierKind === 'walk');
  const bound = $derived(modifierKind === 'walk' ? 300 : 20);
  const duplicate = $derived(modifiers.some(mod => mod.kind === modifierKind &&
    (!('damageType' in mod) || mod.damageType === (damageType || null))));
  const canInsert = $derived(!duplicate && (modifierKind === 'restReduction'
    ? !!reductionProfile && !modifiers.length && validReductionAmount(amount, reductionProfile)
      && (!reductionProfile.blockingEffect || causeCandidates.some(effect => effect.id === causeEffectId))
    : !numeric || (Number.isSafeInteger(amount) && !!amount && Math.abs(amount) <= bound)));
  const validReductions = $derived(modifiers.every(mod => mod.kind !== 'restReduction'
    || ((sameReductionSource || reductionProfile != null) && validReductionAmount(mod.amount, correctionProfile(mod.profile)))));

  onMount(() => heading?.focus({preventScroll: true}));

  async function search(start: number, kind: string, text: string) {
    const req = sourceRequests.begin();
    searchError = '';
    searching = true;
    try {
      const page = await readBuilderCatalog(campaignId, {kind, query: text, offset: start, limit: 25}, req.signal);
      if (!req.current()) return;
      options = start ? [...options, ...page.entries] : page.entries;
      offset = page.nextOffset;
    } catch (error) {
      if (req.current()) searchError = builderError(error, 'Ricerca nel Compendium non disponibile.');
    } finally {
      if (req.current()) searching = false;
    }
  }

  $effect(() => {
    if (sourceMode !== 'catalog' || reference) return;
    const kind = sourceKind;
    const text = query.trim();
    void searchAttempt;
    options = [];
    offset = null;
    searching = true;
    searchError = '';
    const timer = setTimeout(() => void search(0, kind, text), 180);
    return () => { clearTimeout(timer); sourceRequests.cancel(); };
  });

  $effect(() => {
    const ref = reference;
    if (sourceMode !== 'catalog' || !ref) return;
    const ctl = new AbortController();
    void readEntry(campaignId, ref, undefined, ctl.signal).then(result => {
      if (ctl.signal.aborted) return;
      const lifecycle = result.data.effectLifecycle;
      areaSourceKey = lifecycle && typeof lifecycle === 'object' && Object.hasOwn(lifecycle, 'wholeTargetInside') ? referenceKey(ref) : '';
      const profile = result.data.restReduction as ReductionProfile | undefined;
      reduction = profile?.version === 1 ? {source: referenceKey(ref), profile} : undefined;
    }).catch(() => { /* Keep optional source-specific controls hidden if the source cannot be read. */ });
    return () => ctl.abort();
  });

  function select(entry: CatalogOption) {
    reference = entry.reference;
    sourceLabel = entry.name;
    wholeTargetInside = Boolean(original?.reference && referenceKey(original.reference) === referenceKey(entry.reference)
      && original.wholeTargetInside);
    if (!name.trim()) name = entry.name;
  }

  function addModifier() {
    if (!canInsert) return;
    if (modifierKind === 'armorClass' || modifierKind === 'initiative' || modifierKind === 'walk') {
      if (!Number.isSafeInteger(amount) || !amount) return;
      modifiers.push({kind: modifierKind, amount});
    } else if (modifierKind === 'restReduction') {
      if (!reductionProfile || amount === undefined) return;
      modifiers.push({kind: modifierKind, amount, causeEffectId: reductionProfile.blockingEffect ? causeEffectId : undefined});
    } else modifiers.push({kind: modifierKind, damageType: damageType || null});
    adding = false;
  }

  function submit() {
    if (busy || !canSubmit || adding || !validExhaustion || !validReductions || (sourceMode === 'catalog' && !reference) || !name.trim()) return;
    onapply({name: name.trim(), description: description.trim(), concentration: !exhaustionEdition && (concentration || Boolean(link)),
      modifiers: exhaustionEdition ? [] : [...modifiers], ...(sourceMode === 'catalog' ? {reference} : {}),
      ...(!exhaustionEdition && link ? {concentrationId: link} : {}),
      ...(supportsAreaAttestation ? {wholeTargetInside} : {}),
      ...(exhaustionEdition ? {exhaustionLevel} : {})});
  }
</script>

<form class="effect-editor" data-pwa-update-blocked onsubmit={(e) => { e.preventDefault(); submit(); }}>
  {#if showHeading}<h3 tabindex="-1" bind:this={heading}>{initial ? 'Correggi effetto' : 'Applica effetto'}</h3>{/if}
  <fieldset disabled={busy}>
    <label>Fonte <select aria-label="Fonte dell’effetto" bind:value={sourceMode}>
      <option value="custom">Personalizzato</option><option value="catalog">Compendium</option>
    </select></label>
    {#if sourceMode === 'catalog'}
      {#if reference}
        <p>{sourceLabel} · {reference.entryId} · {reference.packVersion} · rev. {reference.revision}</p>
        <button type="button" class="shell-button" onclick={() => { reference = undefined; }}>Cambia fonte</button>
      {:else}
        <label>Tipo di voce <select bind:value={sourceKind}>{#each Object.entries(kinds) as [key, title]}<option value={key}>{title}</option>{/each}</select></label>
        <label>Cerca nel Compendium <input type="search" bind:value={query} /></label>
        {#if searchError}<p role="alert">{searchError}</p><button type="button" onclick={() => searchAttempt++}>Riprova ricerca</button>{/if}
        {#if options.length}
          <ul class="source-options">
            {#each options as entry}
              <li><button type="button" onclick={() => select(entry)}>{entry.name}<small>{entry.sourceName} · {entry.reference.packVersion}</small></button></li>
            {/each}
          </ul>
        {:else if !searching && !searchError}<p>Nessuna voce trovata.</p>{/if}
        {#if searching}<p role="status">Ricerca in corso…</p>
        {:else if offset !== null}<button type="button" onclick={() => offset !== null && search(offset, sourceKind, query.trim())}>Mostra altre voci</button>{/if}
      {/if}
    {/if}
    <label>Nome dell’effetto <input required maxlength="160" bind:value={name} oninput={() => { editedName = true; }} /></label>
    <label>Descrizione e regole da risolvere al tavolo <textarea rows="3" maxlength="8000" bind:value={description}></textarea></label>
    {#if supportsAreaAttestation}
      <label class="inline"><input type="checkbox" bind:checked={wholeTargetInside} /> Il bersaglio è interamente nell’area.</label>
    {/if}
    {#if exhaustionEdition}
      <label>Livello di Esaurimento · {exhaustionEdition}
        <input type="number" step="1" min="1" max="6" required bind:value={exhaustionLevel} />
      </label>
    {:else}
      {#if concentrationTargets.length}
        <label>Collega a una concentrazione attiva
          <select bind:value={link}>
            <option value="">Nessun collegamento</option>
            {#each concentrationTargets as target (target.id)}
              <option value={target.id}>{target.title} · {target.characterName}</option>
            {/each}
          </select>
        </label>
      {/if}
      {#if !link}
        <label class="inline"><input type="checkbox" bind:checked={concentration} aria-describedby={uid + '-annotation'} /> Concentrazione</label>
        <small id={uid + '-annotation'}>Annotazione della concentrazione risolta al tavolo.</small>
      {/if}
    <h4>Modificatori dichiarati</h4>
    {#each modifiers as mod, index}
      <div class="modifier"><span>{describeEffectModifier(mod)}</span><button type="button" aria-label={'Rimuovi ' + describeEffectModifier(mod)} onclick={() => modifiers.splice(index, 1)}>Rimuovi</button></div>
      {#if mod.kind === 'restReduction' && original}
        {@const bounds = reductionAmountBounds(correctionProfile(mod.profile))}
        <label>Correggi l’entità osservata
          {#if bounds.hint}<small>{bounds.hint}</small>{/if}
          <input type="number" step="1" min={bounds.min} max={bounds.max} required
            value={mod.amount} oninput={event => mod.amount = event.currentTarget.valueAsNumber} />
        </label>
      {/if}
    {/each}
    {#if adding}
      <label>Tipo di modificatore <select bind:value={modifierKind}>{#each Object.entries(effectModifierLabels) as [key, title]}
        {#if key !== 'restReduction' || reductionProfile}<option value={key}>{title}</option>{/if}
      {/each}</select></label>
      {#if modifierKind === 'restReduction' && reductionProfile}
        {@const bounds = reductionAmountBounds(reductionProfile)}
        <p>{reductionTargets[reductionProfile.stat]} · {reductionRestoration[reductionProfile.restoration]}</p>
        <label>Entità della riduzione osservata
          {#if bounds.hint}<small>{bounds.hint}</small>{/if}
          <input type="number" step="1" min={bounds.min} max={bounds.max} bind:value={amount} />
        </label>
        {#if reductionProfile.blockingEffect}
          <label>Condizione che ha causato la riduzione
            <select bind:value={causeEffectId}>
              <option value="">Seleziona un effetto attivo</option>
              {#each causeCandidates as effect (effect.id)}<option value={effect.id}>{effect.name}</option>{/each}
            </select>
          </label>
        {/if}
      {:else if numeric}
        <label>{modifierKind === 'walk' ? 'Variazione in piedi' : 'Variazione'} <input type="number" step="1" min={-bound} max={bound} bind:value={amount} /></label>
      {:else}
        <label>Tipo di danno <select bind:value={damageType}><option value="">Tutti i tipi di danno</option>{#each damageTypeKeys.filter(type => type !== 'generic') as type}<option value={type}>{damageTypes[type]}</option>{/each}</select></label>
      {/if}
      {#if duplicate}<p role="status">Questo modificatore è già presente.</p>{/if}
      <div class="buttons"><button type="button" disabled={!canInsert} onclick={addModifier}>Inserisci modificatore</button><button type="button" onclick={() => adding = false}>Scarta modificatore</button></div>
    {:else}
      <button type="button" disabled={modifiers.length >= 12} onclick={() => adding = true}>Aggiungi modificatore</button>
    {/if}
    {/if}
    <div class="buttons"><button class="shell-button shell-primary" type="submit" disabled={!canSubmit || !validExhaustion || !validReductions || adding || !name.trim() || (sourceMode === 'catalog' && !reference)}>{initial ? 'Salva correzione' : 'Conferma applicazione'}</button>
      <button type="button" class="shell-button" onclick={oncancel}>Annulla</button></div>
  </fieldset>
</form>

<style>
  .effect-editor, fieldset, label { display: grid; gap: var(--space-2); }
  .effect-editor { padding-block: var(--space-4); }
  fieldset { margin: 0; border: 0; padding: 0; gap: var(--space-3); min-inline-size: 0; }
  h3, h4, p { margin: 0; }
  h3 { font: 1.3rem/1.2 var(--heading); }
  h4, label { font: var(--weight-semibold) var(--label-size)/1.3 var(--sans); }
  p, small { overflow-wrap: anywhere; color: var(--muted); }
  input:not([type=checkbox]), select, textarea { width: 100%; }
  .inline, .buttons, .modifier { display: flex; flex-wrap: wrap; align-items: center; gap: var(--space-2); }
  .source-options { max-height: 12rem; overflow: auto; margin: 0; padding: 0; list-style: none; }
  .source-options button { width: 100%; display: grid; text-align: start; padding: var(--space-2); }
  .buttons { margin-block-start: var(--space-2); }
</style>
