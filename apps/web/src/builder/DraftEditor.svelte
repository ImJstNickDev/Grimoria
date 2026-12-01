<script lang="ts">
  import { onDestroy, tick, untrack } from 'svelte';
  import { errorStatus } from '../campaigns/api';
  import { latestRequest } from '../campaigns/view';
  import { readEntry } from '../catalog/api';
  import { validateTextInput } from '../ui/text-input';
  import {
    activateDraft, builderError, discardProvisionalDraft, evaluateDraft, readBuilderCatalog, readCatalogKinds, readDraft, referenceKey, saveDraft,
    type CatalogOption, type Draft, type DraftChanges, type DraftMode, type EntryRef, type Evaluation,
  } from './api';
  import DraftArmorPolicy from './DraftArmorPolicy.svelte';
  import BuilderCompendium from './BuilderCompendium.svelte';
  import {
    draftModeLabel, draftOnRefresh, hasUnsavedWizardStep, pruneTranscription, transcriptionReferences,
    hasSubclassStep, trimBuildLevels, unretainedChoices, wizardOnRefresh, type BuilderSession, type DraftBuffer,
  } from './draft-session';
  import GuidedBuilder from './GuidedBuilder.svelte';
  import GuidedBuilderHeader from './GuidedBuilderHeader.svelte';
  import { isMulticlass } from './origin-progression';
  import RuleOverrides from './RuleOverrides.svelte';
  import type { WizardStep } from './step-types';
  import Transcription from './Transcription.svelte';
  import TranscriptionIdentity from './TranscriptionIdentity.svelte';
  import { newTranscription } from './transcription';
  import './builder.css';
  import './focused-builder.css';

  let {campaignId, draftId, mode, accountId, isDm, session = $bindable(), revision, activeCharacterId,
    compendiumAvailable, onBack, onOpenSheet, onUpdate}: {
    campaignId: string;
    draftId: string;
    mode: DraftMode;
    accountId: string;
    isDm: boolean;
    session: BuilderSession;
    revision: number;
    activeCharacterId?: string | null;
    compendiumAvailable: boolean;
    onBack: (unavailable?: boolean) => void;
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
  let refreshAfterWrite = false;
  let heading = $state<HTMLHeadingElement>();
  let exitButton = $state<HTMLButtonElement>();
  let cancelExit = $state<HTMLButtonElement>();
  let exitDialog = $state<HTMLDialogElement>();
  let exitProblem = $state('');
  let compendiumButton = $state<HTMLButtonElement>();
  let compendiumOpen = $state(false);
  let transcriptionForm = $state<HTMLFormElement>();
  let focused = false;
  let draft = $state<Draft | null>(null);
  let catalog = $state<CatalogOption[]>([]);
  let referenceLabels = $state<CatalogOption[]>([]);
  let evaluation = $state<Evaluation | null>(null);
  let failure = $state('');
  let catalogError = $state('');
  let catalogLoading = $state(false);
  let problem = $state('');
  let previewProblem = $state('');
  let notice = $state('');
  let conflict = $state(false);
  let reading = $state(false);
  let previewing = $state(false);
  let writing = $state<'save' | 'activate' | 'discard' | null>(null);
  let refreshPreview = $state(0);
  let loadedOriginReview = $state(false);
  let profileValid = $state(true);
  const work = $derived(session.buffer?.draftId === draftId ? session.buffer : null);
  const guided = $derived(mode === 'guided');
  const provisional = $derived(session.provisional?.draftId === draftId ? session.provisional : null);
  const wizard = $derived(session.wizard?.draftId === draftId ? session.wizard : null);
  const wizardStep = $derived(wizard?.step ?? 'species');
  const wizardDirty = $derived(hasUnsavedWizardStep(wizard));
  const workToKeep = $derived(Boolean(work?.dirty || wizardDirty || provisional || !profileValid));
  let subclassSkipped = $state(false);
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
    !!work && !busy && !reading && !previewing && !previewProblem && !noActiveSlot && !!nameInput.value && !nameInput.error && profileValid
    && (draft?.mode === 'transcription' || (wizardStep === 'profile'
      && evaluation?.complete === true && work.build.classes.length === work.targetLevel)),
  );
  const canSave = $derived(
    !!work && !busy && !reading && !nameInput.error && profileValid
    && workToKeep,
  );

  function accept(next: Draft, discardEdits = false) {
    if (draft && next.revision < draft.revision) return;
    const opening = provisional;
    if (opening && next.revision !== opening.revision) session.provisional = null;
    if (!discardEdits && guided && work && work.revision !== next.revision
      && (work.dirty || wizardDirty || opening || !profileValid || exitDialog?.open)) {
      draft = next;
      conflict = true;
      evaluation = null;
      previewing = false;
      return;
    }
    if (next.characterId) {
      session.buffer = null;
      session.wizard = null;
      session.provisional = null;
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
        session.provisional = null;
        catalog = [];
        if (guided) onBack(true);
      }
      failure = builderError(error, 'La bozza non è disponibile.');
    } finally {
      if (request.current()) reading = false;
    }
  }

  async function loadCatalog() {
    const request = catalogRequests.begin();
    catalogLoading = true;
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
    } finally {
      if (request.current()) catalogLoading = false;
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

  function refreshDraft() {
    previews.cancel();
    evaluation = null;
    void loadDraft();
    void loadCatalog();
  }

  $effect(() => {
    void revision;
    untrack(() => {
      if (writing !== null) refreshAfterWrite = true;
      else refreshDraft();
    });
  });

  $effect(() => {
    if (!compendiumAvailable) compendiumOpen = false;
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
    if (!wizard || writing !== null || reading || !profileValid) return;
    session.wizard = {...wizard, step};
    subclassSkipped = false;
    notice = '';
  }

  $effect(() => {
    if (!pending && writing === null && wizard?.step === 'subclass' && evaluation && !hasSubclassStep(evaluation)) {
      session.wizard = {...wizard, step: 'class'};
      subclassSkipped = true;
    }
  });

  function changeMulticlass(multiclass: boolean, build = work?.build) {
    if (!build) return;
    update({multiclass, build});
  }

  async function write(activate: boolean, exit = false) {
    const buffer = work;
    if (!buffer || !(activate ? canActivate : canSave)) return;
    if (activate && transcriptionForm && !transcriptionForm.reportValidity()) return;
    writing = activate ? 'activate' : 'save';
    problem = '';
    exitProblem = '';
    notice = '';
    previewProblem = '';
    dataRequests.cancel();
    previews.cancel();
    previewing = false;
    try {
      let version = buffer.revision;
      const stepToSave = draft?.mode === 'guided' ? wizardStep : undefined;
      if (workToKeep || (activate && draft?.mode === 'transcription' && !buffer.transcription)) {
        const saved = await saveDraft(campaignId, draftId, {...changes(buffer), wizardStep: stepToSave});
        version = saved.revision;
        if (disposed) return;
        session.provisional = null;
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
      } else if (exit) {
        finishLeave();
      } else if (!notice) {
        notice = 'Bozza salvata.';
      }
    } catch (error) {
      if (disposed) return;
      const message = builderError(error, activate ? 'Non è stato possibile attivare il personaggio.' : 'La bozza non è stata salvata.');
      if (exit) exitProblem = message;
      else problem = message;
      if ([401, 403, 404, 409].includes(errorStatus(error) ?? 0)) await loadDraft();
    } finally {
      stopWriting();
    }
  }

  async function reload() {
    problem = '';
    previewProblem = '';
    await loadDraft(true);
    await tick();
    heading?.focus();
  }

  function finishLeave() {
    session.buffer = null;
    session.wizard = null;
    session.provisional = null;
    onBack();
  }

  function leave() {
    if (writing !== null) return;
    if (!workToKeep) {
      finishLeave();
    } else if (guided) {
      exitProblem = conflict ? 'La versione salvata è cambiata. Puoi tornare alla tappa o scartare le modifiche locali.' : '';
      exitDialog?.showModal();
      cancelExit?.focus();
    } else if (window.confirm('Vuoi tornare all’elenco e scartare le modifiche non salvate?')) {
      finishLeave();
    }
  }

  function closeExit(event?: Event) {
    event?.preventDefault();
    if (writing !== null) return;
    exitDialog?.close();
    exitButton?.focus();
  }

  function exitKeys(event: KeyboardEvent) {
    if (event.key !== 'Tab' || !exitDialog?.open) return;
    const buttons = [...exitDialog.querySelectorAll<HTMLButtonElement>('button:not(:disabled)')];
    const first = buttons[0];
    const last = buttons.at(-1);
    if (!first || (event.shiftKey ? document.activeElement === first : document.activeElement === last)) {
      event.preventDefault();
      (event.shiftKey ? last : first)?.focus();
    }
  }

  function stopWriting() {
    if (disposed) return;
    writing = null;
    if (exitDialog?.open) void tick().then(() => {
      if (exitDialog?.open && !exitDialog.contains(document.activeElement)) cancelExit?.focus();
    });
    if (!refreshAfterWrite) return;
    refreshAfterWrite = false;
    if (session.view?.type === 'draft' && session.view.id === draftId) refreshDraft();
  }

  async function discard() {
    if (writing !== null) return;
    const opening = provisional;
    if (!opening) {
      finishLeave();
      return;
    }
    writing = 'discard';
    exitProblem = '';
    try {
      await discardProvisionalDraft(campaignId, draftId, opening.revision, opening.discardToken);
      if (!disposed) finishLeave();
    } catch (error) {
      if (disposed) return;
      const status = errorStatus(error);
      if (status === 409) {
        session.provisional = null;
        conflict = true;
        exitProblem = 'La bozza è stata aggiornata. La versione salvata resta in Personaggi.';
      } else {
        exitProblem = builderError(error, 'La nuova bozza non è stata rimossa. Riprova.');
        if ([401, 403, 404].includes(status ?? 0)) await loadDraft();
      }
    } finally {
      stopWriting();
    }
  }

  function closeCompendium() {
    compendiumOpen = false;
    compendiumButton?.focus();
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

<section class="builder-workspace" class:builder-guided={guided} aria-labelledby={uid + '-title'}
  data-builder-editor
  data-builder-dirty={workToKeep ? '' : undefined}
  data-pwa-update-blocked={workToKeep || writing !== null ? '' : undefined}
  data-builder-writing={writing !== null ? '' : undefined}>
  {#if guided}
    <GuidedBuilderHeader titleId={uid + '-title'} bind:heading name={work?.name}>
      {#snippet actions()}
        <button type="button" class="campaign-back" bind:this={exitButton} onclick={leave}
          aria-haspopup={workToKeep ? 'dialog' : undefined} disabled={writing !== null}>
          <span aria-hidden="true">←</span> Torna ai personaggi
        </button>
        {#if compendiumAvailable}
          <button type="button" aria-haspopup="dialog" bind:this={compendiumButton} onclick={() => compendiumOpen = true}
            disabled={writing !== null}>Consulta il Compendium</button>
        {/if}
      {/snippet}
    </GuidedBuilderHeader>
    <dialog class="builder-dialog" bind:this={exitDialog} oncancel={closeExit} onkeydown={exitKeys}
      aria-labelledby={uid + '-exit-title'} aria-describedby={uid + '-exit-description'}
      aria-busy={writing !== null}>
      <h2 id={uid + '-exit-title'}>Uscire dal Character Builder?</h2>
      <p id={uid + '-exit-description'}>
        {provisional
          ? 'Puoi salvare la bozza in Personaggi oppure rimuoverla. Un eventuale personaggio collegato resta in Personaggi.'
          : 'Se scarti le modifiche, in Personaggi resterà l’ultima versione salvata della bozza.'}
      </p>
      {#if exitProblem || nameInput.error || !profileValid}
        <p class="campaign-problem" role="alert">{exitProblem || nameInput.error || 'Correggi i campi del profilo prima di salvare.'}</p>
      {/if}
      {#if writing !== null}<p class="campaign-muted" role="status">{writing === 'discard' ? 'Rimozione della bozza…' : 'Salvataggio della bozza…'}</p>{/if}
      <div class="campaign-actions">
        <button type="button" class="campaign-primary" onclick={() => write(false, true)} disabled={!canSave}>Salva ed esci</button>
        <button type="button" class="campaign-danger" onclick={discard} disabled={writing !== null}>
          {provisional ? 'Scarta nuova bozza' : 'Scarta modifiche'}
        </button>
        <button type="button" bind:this={cancelExit} onclick={closeExit} disabled={writing !== null}>Annulla</button>
      </div>
    </dialog>
    {#if compendiumAvailable && compendiumOpen}
      <BuilderCompendium {campaignId} {revision} onClose={closeCompendium} />
    {/if}
  {:else}
    <button type="button" class="campaign-back" onclick={leave} disabled={writing !== null}><span aria-hidden="true">←</span> Tutti i personaggi</button>
    <header class="builder-header">
      <h3 id={uid + '-title'} tabindex="-1" bind:this={heading}>{draft ? draftModeLabel[draft.mode] : 'Bozza personaggio'}</h3>
      {#if work?.name}<p class="campaign-muted">{work.name}</p>{/if}
    </header>
  {/if}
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
      <GuidedBuilder {campaignId} catalogRevision={revision} {catalogLoading} catalogUnavailable={Boolean(catalogError)}
        name={work.name} input={work.build}
        targetLevel={work.targetLevel} {multiclass} {evaluation} {options} {originReview} {subclassSkipped}
        disabled={busy} {pending} step={wizardStep} navigationDisabled={reading || writing !== null || !profileValid}
        onStep={changeWizardStep} onProfileValidity={(valid) => { profileValid = valid; }} onName={(name) => update({name})} onChange={(build) => update({build})}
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
