<script lang="ts">
  import { onDestroy, tick, untrack } from 'svelte';
  import { errorStatus } from '../campaigns/api';
  import { latestRequest } from '../campaigns/view';
  import { readEntry } from '../catalog/api';
  import { validateTextInput } from '../ui/text-input';
  import {
    activateDraft, builderError, evaluateDraft, readBuilderCatalog, readCatalogKinds, readDraft, referenceKey, saveDraft,
    type CatalogOption, type Draft, type DraftChanges, type EntryRef, type Evaluation,
  } from './api';
  import DraftArmorPolicy from './DraftArmorPolicy.svelte';
  import {
    draftModeLabel, draftOnRefresh, hasUnsavedWizardStep, pruneTranscription, transcriptionReferences,
    trimBuildLevels, unretainedChoices, wizardOnRefresh, type BuilderSession, type DraftBuffer,
  } from './draft-session';
  import GuidedBuilder from './GuidedBuilder.svelte';
  import { isMulticlass } from './origin-progression';
  import RuleOverrides from './RuleOverrides.svelte';
  import type { WizardStep } from './step-types';
  import Transcription from './Transcription.svelte';
  import TranscriptionIdentity from './TranscriptionIdentity.svelte';
  import { newTranscription } from './transcription';
  import './builder.css';

  let {campaignId, draftId, accountId, isDm, session = $bindable(), revision, activeCharacterId, onBack, onOpenSheet, onUpdate}: {
    campaignId: string;
    draftId: string;
    accountId: string;
    isDm: boolean;
    session: BuilderSession;
    revision: number;
    activeCharacterId?: string | null;
    onBack: () => void;
    onOpenSheet: (characterId: string) => void;
    onUpdate: () => void;
  } = $props();
  const uid = $props.id();
  const freshTranscription = newTranscription();
  const dataRequests = latestRequest();
  const catalogRequests = latestRequest();
  const nameRequests = latestRequest();
  const previews = latestRequest();
  let disposed = false;
  let heading = $state<HTMLHeadingElement>();
  let transcriptionForm = $state<HTMLFormElement>();
  let focused = false;
  let draft = $state<Draft | null>(null);
  let catalog = $state<CatalogOption[]>([]);
  let referenceLabels = $state<CatalogOption[]>([]);
  let evaluation = $state<Evaluation | null>(null);
  let failure = $state('');
  let catalogError = $state('');
  let problem = $state('');
  let previewProblem = $state('');
  let notice = $state('');
  let conflict = $state(false);
  let reading = $state(false);
  let previewing = $state(false);
  let writing = $state<'save' | 'activate' | null>(null);
  let refreshPreview = $state(0);
  let loadedOriginReview = $state(false);
  const work = $derived(session.buffer?.draftId === draftId ? session.buffer : null);
  const wizard = $derived(session.wizard?.draftId === draftId ? session.wizard : null);
  const wizardStep = $derived(wizard?.step ?? 'species');
  const wizardDirty = $derived(hasUnsavedWizardStep(wizard));
  const multiclass = $derived(work?.multiclass ?? Boolean(work && (
    isMulticlass(work.build.classes) || (work.build.classes.length > 0 && work.build.classes.length < work.targetLevel)
  )));
  const options = $derived([...new Map([...referenceLabels, ...catalog].map(option => [referenceKey(option.reference), option])).values()]);
  const ownsDraft = $derived(draft?.accountId === accountId && !isDm);
  const nameInput = $derived(validateTextInput(work?.name ?? '', 100, false));
  const busy = $derived(!ownsDraft || writing !== null || conflict);
  const pending = $derived(reading || previewing || Boolean(previewProblem) || conflict);
  const originReview = $derived(loadedOriginReview || evaluation?.originChoicesNeedReview === true);
  const noActiveSlot = $derived(Boolean(activeCharacterId && activeCharacterId !== draft?.legacyCharacterId));
  const canActivate = $derived(
    !!work && !busy && !reading && !previewing && !previewProblem && !noActiveSlot && !!nameInput.value && !nameInput.error
    && (draft?.mode === 'transcription' || (wizardStep === 'profile'
      && evaluation?.complete === true && work.build.classes.length === work.targetLevel)),
  );
  const canSave = $derived(
    !!work && !busy && !reading && !nameInput.error
    && (work.dirty || wizardDirty),
  );

  function accept(next: Draft, discardEdits = false) {
    if (draft && next.revision < draft.revision) return;
    if (next.characterId) {
      session.buffer = null;
      session.wizard = null;
      onOpenSheet(next.characterId);
      return;
    }
    draft = next;
    const {buffer, conflicted} = draftOnRefresh(discardEdits ? null : work, next);
    session.buffer = buffer;
    conflict = conflicted;
    evaluation = next.evaluation ?? null;
    loadedOriginReview = next.evaluation?.originChoicesNeedReview === true || (!discardEdits && loadedOriginReview);
    previewing = next.mode === 'guided' && buffer.dirty && !conflicted;
    if (!conflicted) session.wizard = wizardOnRefresh(discardEdits ? null : wizard, next);
  }

  async function checkLocalReferences(buffer: DraftBuffer, signal: AbortSignal) {
    const original = buffer.transcription;
    if (!original) return null;
    const distinct = new Map(transcriptionReferences(original).map(ref => [referenceKey(ref), ref]));
    const results = await Promise.all([...distinct].map(async ([key, ref]) => {
      try {
        const detail = await readEntry(campaignId, ref, undefined, signal);
        return detail.packId === ref.packId && detail.version === ref.packVersion && detail.revision === ref.revision ? key : null;
      } catch (error) {
        if ([403, 404].includes(errorStatus(error) ?? 0)) return null;
        throw error;
      }
    }));
    const visible = new Set(results.filter(key => key !== null));
    return pruneTranscription(original, ref => visible.has(referenceKey(ref)));
  }

  async function loadDraft(discardEdits = false) {
    const request = dataRequests.begin();
    reading = true;
    failure = '';
    try {
      const next = await readDraft(campaignId, draftId, request.signal);
      if (!request.current()) return;
      const current = work;
      if (session.needsReferenceCheck && current?.dirty && current.transcription && !discardEdits && !next.characterId) {
        const transcription = await checkLocalReferences(current, request.signal);
        if (!request.current()) return;
        if (work === current && transcription) {
          session.buffer = {...current, transcription};
          if (transcriptionReferences(transcription).length !== transcriptionReferences(current.transcription).length) {
            notice = 'Le voci del Compendium divenute inaccessibili sono state rimosse dalle modifiche locali.';
          }
        }
      }
      session.needsReferenceCheck = false;
      accept(next, discardEdits);
    } catch (error) {
      if (!request.current()) return;
      draft = null;
      evaluation = null;
      if ([401, 403, 404].includes(errorStatus(error) ?? 0)) {
        session.buffer = null;
        session.wizard = null;
        catalog = [];
      }
      failure = builderError(error, 'La bozza non è disponibile.');
    } finally {
      if (request.current()) reading = false;
    }
  }

  async function loadCatalog() {
    const request = catalogRequests.begin();
    catalog = [];
    referenceLabels = [];
    catalogError = '';
    try {
      const kinds = draft?.mode === 'transcription' ? ['class', 'species', 'background'] : ['class', 'species', 'background', 'armor', 'shield'];
      const entries = await readCatalogKinds(campaignId, kinds, request.signal);
      if (request.current()) catalog = entries;
    } catch (error) {
      if (!request.current()) return;
      catalog = [];
      catalogError = builderError(error, 'Le opzioni del Compendium non sono disponibili.');
    }
  }

  $effect(() => {
    const report = evaluation;
    const source = catalog;
    const transcription = draft?.mode === 'transcription' ? work?.transcription : null;
    const refs = transcription ? transcriptionReferences(transcription) : report?.references
      ?? report?.grants.flatMap(grant => grant.benefit.entry ? [grant.source, grant.benefit.entry] : [grant.source]);
    if (refs?.length) untrack(() => void resolveReferenceLabels(refs, source));
    return () => nameRequests.cancel();
  });

  async function resolveReferenceLabels(refs: EntryRef[], primary: CatalogOption[]) {
    const request = nameRequests.begin();
    const known = new Set([...primary, ...referenceLabels].map(option => referenceKey(option.reference)));
    const distinct = new Map(refs.map(ref => [referenceKey(ref), ref]));
    const results = await Promise.allSettled([...distinct].filter(([key]) => !known.has(key)).map(async ([, reference]) => {
      const {id, packId, version, revision, kind, name, source, sourceName, edition, data} = await readEntry(campaignId, reference, undefined, request.signal);
      if (id !== reference.entryId || packId !== reference.packId || version !== reference.packVersion || revision !== reference.revision) return null;
      const proficiencyCategory = kind === 'proficiency' && typeof data.category === 'string' ? data.category : undefined;
      return {reference, kind, name, source, sourceName, edition, selectable: false, proficiencyCategory};
    }));
    if (!request.current()) return;
    const entries = results.flatMap(result => result.status === 'fulfilled' && result.value ? [result.value] : []);
    if (entries.length) referenceLabels = [...referenceLabels, ...entries];
  }

  $effect(() => {
    void revision;
    untrack(() => {
      previews.cancel();
      evaluation = null;
      void loadDraft();
      void loadCatalog();
    });
  });

  $effect(() => {
    if (heading && !focused) {
      focused = true;
      heading.focus();
    }
  });

  function changes(buffer: DraftBuffer): DraftChanges {
    return {
      revision: buffer.revision, name: buffer.name, build: buffer.build,
      targetLevel: buffer.targetLevel, transcription: draft?.mode === 'transcription' ? (buffer.transcription ?? freshTranscription) : undefined,
      policy: buffer.policy, multiclass: buffer.multiclass,
    };
  }

  function update(patch: Partial<DraftChanges>) {
    if (!work || busy) return;
    // Invalidate the evaluation on the same keystroke that changes the form.
    previews.cancel();
    previewing = draft?.mode === 'guided';
    session.buffer = {...work, ...patch, dirty: true};
    problem = '';
    notice = '';
  }

  $effect(() => {
    const buffer = work;
    void refreshPreview;
    if (!buffer?.dirty || draft?.mode !== 'guided' || conflict || reading || writing !== null) return;
    const request = previews.begin();
    previewing = true;
    previewProblem = '';
    const pending = window.setTimeout(async () => {
      try {
        const result = await evaluateDraft(campaignId, draftId, changes(buffer), request.signal);
        if (request.current() && work === buffer) evaluation = result.evaluation ?? null;
      } catch (error) {
        if (!request.current() || work !== buffer) return;
        previewProblem = builderError(error, 'Il calcolo della scheda non è riuscito.');
        if (errorStatus(error) === 409) {
          problem = '';
          await loadDraft();
        }
      } finally {
        if (request.current() && work === buffer) previewing = false;
      }
    }, 250);
    return () => {
      clearTimeout(pending);
      if (request.current()) previews.cancel();
    };
  });

  function changeTargetLevel(targetLevel: number, build = work?.build) {
    if (!build || !Number.isInteger(targetLevel) || targetLevel < 1 || targetLevel > 20) return;
    update({targetLevel, build: trimBuildLevels(build, targetLevel)});
  }

  function changeWizardStep(step: WizardStep) {
    if (!wizard || writing !== null || reading) return;
    session.wizard = {...wizard, step};
    notice = '';
  }

  function changeMulticlass(multiclass: boolean, build = work?.build) {
    if (!build) return;
    update({multiclass, build});
  }

  async function write(activate: boolean) {
    const buffer = work;
    if (!buffer || !(activate ? canActivate : canSave)) return;
    if (activate && transcriptionForm && !transcriptionForm.reportValidity()) return;
    writing = activate ? 'activate' : 'save';
    problem = '';
    notice = '';
    previewProblem = '';
    dataRequests.cancel();
    previews.cancel();
    previewing = false;
    try {
      let version = buffer.revision;
      const stepToSave = draft?.mode === 'guided' ? wizardStep : undefined;
      if (buffer.dirty || wizardDirty || (activate && draft?.mode === 'transcription' && !buffer.transcription)) {
        const saved = await saveDraft(campaignId, draftId, {...changes(buffer), wizardStep: stepToSave});
        version = saved.revision;
        if (disposed) return;
        const dropped = saved.evaluation ? unretainedChoices(buffer.build, saved.evaluation).length : 0;
        if (dropped && !activate) {
          notice = dropped === 1
            ? 'Bozza salvata. Una scelta incompatibile è stata rimossa.'
            : 'Bozza salvata. Le scelte incompatibili sono state rimosse.';
        }
        accept(saved, true);
      }
      if (activate) {
        const sheet = await activateDraft(campaignId, draftId, version);
        if (disposed) return;
        session.buffer = null;
        session.wizard = null;
        onOpenSheet(sheet.id);
        onUpdate();
      } else if (!notice) {
        notice = 'Bozza salvata.';
      }
    } catch (error) {
      if (disposed) return;
      problem = builderError(error, activate ? 'Non è stato possibile attivare il personaggio.' : 'La bozza non è stata salvata.');
      if ([401, 403, 404, 409].includes(errorStatus(error) ?? 0)) await loadDraft();
    } finally {
      if (!disposed) writing = null;
    }
  }

  async function reload() {
    problem = '';
    previewProblem = '';
    await loadDraft(true);
    await tick();
    heading?.focus();
  }

  function leave() {
    if (writing !== null) return;
    if ((work?.dirty || wizardDirty) && !window.confirm('Vuoi tornare all’elenco e scartare le modifiche non salvate?')) return;
    session.buffer = null;
    session.wizard = null;
    onBack();
  }

  const searchReferences = async (query: string, kind: string, signal: AbortSignal) =>
    (await readBuilderCatalog(campaignId, {query, kind, limit: 50}, signal)).entries;

  onDestroy(() => {
    disposed = true;
    dataRequests.cancel();
    catalogRequests.cancel();
    nameRequests.cancel();
    previews.cancel();
  });
</script>

<section class="builder-workspace" class:builder-guided={draft?.mode === 'guided'} aria-labelledby={uid + '-title'}
  data-builder-editor
  data-pwa-update-blocked={work?.dirty || wizardDirty || writing !== null ? '' : undefined}
  data-builder-writing={writing !== null ? '' : undefined}>
  <button type="button" class="campaign-back" onclick={leave} disabled={writing !== null}><span aria-hidden="true">←</span> Tutti i personaggi</button>
  <header class="builder-header">
    <h3 id={uid + '-title'} tabindex="-1" bind:this={heading}>{draft ? draftModeLabel[draft.mode] : 'Bozza personaggio'}</h3>
    {#if work?.name}<p class="campaign-muted">{work.name}</p>{/if}
  </header>
  {#if failure}
    <p class="campaign-problem" role="alert">{failure}</p>
    <div class="campaign-actions"><button type="button" onclick={() => loadDraft()}>Riprova</button></div>
  {:else if !draft || !work}
    <p class="campaign-muted" role="status">Apertura bozza…</p>
  {:else}
    {#if !ownsDraft}<p class="campaign-muted">Bozza del giocatore. Le scelte di creazione sono modificabili dal giocatore.</p>{/if}
    {#if draft.legacyCharacterId}<p class="campaign-muted">Stai completando la scheda di un tuo personaggio esistente.</p>{/if}
    {#if catalogError}
      <p class="campaign-problem" role="alert">{catalogError}</p>
      <div class="campaign-actions"><button type="button" onclick={loadCatalog}>Ricarica le opzioni</button></div>
    {/if}
    {#if conflict}
      <div class="campaign-inline">
        <p role="alert">La bozza salvata è cambiata. Puoi consultare le tue modifiche qui prima di scartarle e ricaricare la versione salvata.</p>
        <div class="campaign-actions"><button type="button" onclick={reload} disabled={reading}>Scarta modifiche e ricarica</button></div>
      </div>
    {/if}
    {#if draft.mode === 'guided'}
      <GuidedBuilder {campaignId} catalogRevision={revision} name={work.name} input={work.build}
        targetLevel={work.targetLevel} {multiclass} {evaluation} {options} {originReview}
        disabled={busy} {pending} step={wizardStep} navigationDisabled={reading || writing !== null}
        onStep={changeWizardStep} onName={(name) => update({name})} onChange={(build) => update({build})}
        onTargetLevel={changeTargetLevel} onMulticlass={changeMulticlass}>
        {#snippet armor()}
          <DraftArmorPolicy policy={work.policy ?? {}} {evaluation} disabled={busy} {pending} onChange={(policy) => update({policy})} />
        {/snippet}
        {#snippet overrides()}
          {#if isDm && draft}
            <RuleOverrides {campaignId} {draftId} revision={draft.revision} {isDm} mode={draft.evaluation?.armorClassPolicy?.mode}
              disabled={reading || writing !== null} onUpdate={(next) => accept(next)} />
          {/if}
        {/snippet}
        {#snippet feedback()}
          {#if previewing}<p role="status" class="campaign-muted">Aggiornamento delle scelte…</p>{/if}
          {#if previewProblem}
            <p class="campaign-problem" role="alert">{previewProblem}</p>
            <div class="campaign-actions"><button type="button" onclick={() => refreshPreview += 1}>Ricalcola</button></div>
          {/if}
          {@render writeFeedback(wizardStep === 'profile')}
        {/snippet}
        {#snippet save()}
          {#if ownsDraft}{@render saveButton()}{/if}
        {/snippet}
        {#snippet activate()}
          {#if ownsDraft}{@render activateButton()}{/if}
        {/snippet}
      </GuidedBuilder>
    {:else}
      <div class="campaign-form builder-card">
        <label for={uid + '-transcribed-name'}>Nome del personaggio</label>
        <input id={uid + '-transcribed-name'} value={work.name} oninput={(event) => update({name: event.currentTarget.value})}
          disabled={busy} required autocomplete="off" data-op-ignore aria-invalid={Boolean(nameInput.error)}
          aria-describedby={nameInput.error ? uid + '-name-error' : undefined} />
        {#if nameInput.error}<p id={uid + '-name-error'} class="campaign-problem" role="alert">{nameInput.error}</p>{/if}
      </div>
      <form bind:this={transcriptionForm} onsubmit={(event) => event.preventDefault()}>
        <TranscriptionIdentity build={work.build} options={catalog} level={work.transcription?.level ?? freshTranscription.level}
          disabled={busy} onChange={(build) => update({build})} />
        <Transcription bind:value={() => work?.transcription ?? freshTranscription, (transcription) => update({transcription})}
          references={options} disabled={busy} {searchReferences} />
      </form>
      {#if ownsDraft}
        <footer class="builder-footer">
          {@render writeFeedback(true)}
          <div class="campaign-actions">
            {@render saveButton()}
            {@render activateButton()}
          </div>
        </footer>
      {/if}
    {/if}
  {/if}
</section>

{#snippet writeFeedback(showActiveSlot: boolean)}
  {#if problem}<p class="campaign-problem" role="alert">{problem}</p>{/if}
  {#if notice}<p class="campaign-feedback" role="status">{notice}</p>{/if}
  {#if showActiveSlot && ownsDraft && noActiveSlot}<p class="campaign-muted">Hai già un personaggio attivo. Puoi salvare questa bozza.</p>{/if}
{/snippet}

{#snippet saveButton()}
  <button type="button" disabled={!canSave} onclick={() => write(false)}>{writing === 'save' ? 'Salvataggio…' : 'Salva bozza'}</button>
{/snippet}

{#snippet activateButton()}
  <button type="button" class="campaign-primary" disabled={!canActivate} onclick={() => write(true)}>
    {writing === 'activate' ? 'Attivazione…' : draft?.legacyCharacterId ? 'Conferma scheda' : 'Attiva personaggio'}
  </button>
{/snippet}
