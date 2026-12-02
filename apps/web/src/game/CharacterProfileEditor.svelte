<script lang="ts">
  import { getContext, onDestroy, untrack } from 'svelte';
  import {
    alignmentName, alignments, profileDetails, profileLocale, profileNotes, profileValidationError,
    type CharacterProfile, type MeasureField, type ProfileField,
  } from '../builder/profile';
  import BackstoryEditor from '../builder/steps/BackstoryEditor.svelte';
  import ProfileMeasureInput from '../builder/steps/ProfileMeasureInput.svelte';
  import { campaignError, campaignPath, errorStatus } from '../campaigns/api';
  import { latestRequest } from '../campaigns/view';
  import { api, ApiError } from '../ui/api';
  import { newCommandId } from './command';
  import { profileDraftContext, type ProfileDraftStore } from './profile-draft';

  let {campaignId, characterId, revision, onUpdate}: {
    campaignId: string;
    characterId: string;
    revision: number;
    onUpdate: () => void;
  } = $props();
  type Profile = {revision: number; membershipEpoch: string; profile: CharacterProfile | null};
  type ProfileAccess = Profile & {
    canEdit: boolean;
    blockedReason: 'outsideSession' | 'permission' | 'unavailable' | null;
    expectedSessionId: string | null;
    profileFields: Record<ProfileField, boolean>;
  };
  const blockedMessage = {
    outsideSession: 'Puoi modificare il profilo durante una sessione.',
    permission: 'Le modifiche al profilo sono bloccate dai permessi del personaggio.',
    unavailable: 'Il profilo di questo personaggio non è modificabile.',
  };
  const id = $props.id();
  const requests = latestRequest();
  const locale = profileLocale();
  const alignmentCodes = Object.keys(alignments) as (keyof typeof alignments)[];
  const fields: ProfileField[] = [...[...profileDetails, ...profileNotes].map(({key}) => key), 'backstory'];
  const nestedFields = ['code', 'value', 'unit'];
  const serializedFields = [...fields, ...nestedFields];
  const fingerprint = (profile: CharacterProfile | null) => JSON.stringify(profile ?? {}, serializedFields);
  const path = $derived(`${campaignPath(campaignId)}/game/characters/${encodeURIComponent(characterId)}/profile`);
  const draftStore = getContext<ProfileDraftStore | undefined>(profileDraftContext);
  let open = $state(untrack(() => draftStore?.has(characterId) ?? false));
  let access = $state<ProfileAccess | null>(null);
  let baseline = $state<ProfileAccess | null>(null);
  let draft = $state<CharacterProfile>({});
  let resetVersion = $state(0);
  let invalidMeasures = $state<Record<MeasureField, boolean>>({age: false, height: false, weight: false});
  let customAlignment = $state(false);
  let reading = $state(false);
  let writing = $state(false);
  let conflict = $state(false);
  let requiresReview = $state(false);
  let problem = $state('');
  let notice = $state('');
  let disposed = false;
  const measures: MeasureField[] = ['age', 'height', 'weight'];
  const dirty = $derived(baseline !== null && (fingerprint(draft) !== fingerprint(baseline.profile) || measures.some(key => invalidMeasures[key])));
  const blockedFields = $derived(fields.filter(key => !canEditField(key)));
  const submitted = $derived({...draft, ...valuesFrom(baseline?.profile, blockedFields)});
  const hasWritableChanges = $derived(baseline !== null && fingerprint(submitted) !== fingerprint(baseline.profile));
  const invalidMeasure = $derived(measures.some(key => canEditField(key) && invalidMeasures[key]));
  const validation = $derived(profileValidationError(submitted));
  const disabled = $derived(writing || !access?.canEdit);

  function canEditField(key: ProfileField) {
    return access?.canEdit === true && access.profileFields?.[key] !== false;
  }

  function valuesFrom(profile: CharacterProfile | null | undefined, keys: ProfileField[]): CharacterProfile {
    return Object.fromEntries(keys.map(key => [key, profile?.[key]]));
  }

  function fieldDisabled(key: ProfileField) {
    return writing || !canEditField(key);
  }
  const alignment = $derived(draft.alignment);
  const showCustomAlignment = $derived(typeof alignment === 'string' || (alignment === undefined && customAlignment));

  function reset(next: ProfileAccess | null) {
    baseline = next;
    draft = {...next?.profile};
    customAlignment = false;
    invalidMeasures = {age: false, height: false, weight: false};
    conflict = false;
    requiresReview = false;
    resetVersion += 1;
  }

  async function load() {
    const request = requests.begin();
    reading = true;
    try {
      const next = await api<ProfileAccess>(path, {signal: request.signal});
      if (!request.current()) return;
      if (!baseline || baseline.membershipEpoch !== next.membershipEpoch) {
        const recovered = draftStore?.read(characterId, next.membershipEpoch);
        reset(next);
        if (recovered) {
          draft = {...next.profile, ...recovered.changes};
          requiresReview = dirty;
        }
      } else if (!dirty) {
        if (!baseline || fingerprint(next.profile) !== fingerprint(baseline.profile)) reset(next);
        else {
          baseline = next;
          conflict = false;
        }
      } else if (baseline) {
        if (next.expectedSessionId !== baseline.expectedSessionId || fingerprint(next.profile) !== fingerprint(baseline.profile)) {
          conflict = true;
        } else {
          baseline = next;
          conflict = false;
        }
      }
      access = next;
      problem = '';
    } catch (error) {
      if (!request.current()) return;
      if ([401, 403, 404].includes(errorStatus(error) ?? 0)) {
        draftStore?.clear();
        access = null;
        reset(null);
      }
      problem = campaignError(error, 'Impossibile leggere il profilo.');
    } finally {
      if (request.current()) reading = false;
    }
  }

  $effect(() => {
    if (!open) return;
    void revision;
    void path;
    untrack(() => void load());
    return () => requests.cancel();
  });

  $effect(() => {
    if (!draftStore || !baseline) return;
    const membershipEpoch = baseline.membershipEpoch;
    const snapshot = $state.snapshot(draft);
    const changed = fields.filter(key => JSON.stringify(snapshot[key], nestedFields) !== JSON.stringify(baseline?.profile?.[key], nestedFields));
    const changes = valuesFrom(snapshot, changed);
    untrack(() => draftStore.write(characterId, {membershipEpoch, changes}));
  });

  onDestroy(() => { disposed = true; });

  function change<K extends keyof CharacterProfile>(field: K, value: CharacterProfile[K]) {
    draft = {...draft, [field]: value === '' ? undefined : value};
  }

  function changeAlignment(selected: string) {
    customAlignment = selected === 'custom';
    if (customAlignment) {
      if (typeof alignment !== 'string') change('alignment', undefined);
    } else {
      change('alignment', selected ? {code: selected as keyof typeof alignments} : undefined);
    }
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    if (!access?.canEdit || !baseline || !hasWritableChanges || invalidMeasure || validation || conflict || requiresReview || reading || writing || problem) return;
    writing = true;
    notice = '';
    problem = '';
    try {
      const next = await api<Profile>(path, {
        method: 'PUT',
        body: {
          protocolVersion: 1, commandId: newCommandId(), expectedRevision: baseline.revision,
          expectedSessionId: baseline.expectedSessionId, expectedMembershipEpoch: baseline.membershipEpoch, profile: fingerprint(submitted) === '{}' ? null : submitted,
        },
      });
      if (disposed) return;
      requests.cancel();
      reading = false;
      const updated = {...access, ...next};
      const retained = valuesFrom(draft, blockedFields);
      access = updated;
      baseline = updated;
      draft = {...next.profile, ...retained};
      notice = 'Profilo salvato.';
      onUpdate();
    } catch (error) {
      if (disposed) return;
      const status = errorStatus(error);
      if (status === 409 || status === 403 || status === 404) {
        await load();
        if (disposed) return;
        if (!problem) problem = error instanceof ApiError && error.code === 'session_changed'
          ? 'La sessione è cambiata. Controlla il profilo aggiornato prima di salvare.'
          : campaignError(error, 'Il profilo è cambiato durante la modifica.');
        if (status === 409 && dirty && !conflict && access?.canEdit) {
          // A fresh revision may already include an unrelated sheet action.
          notice = problem;
          problem = '';
        }
        onUpdate();
      } else {
        problem = campaignError(error, 'Impossibile salvare il profilo.');
      }
    } finally {
      if (!disposed) writing = false;
    }
  }
</script>

<details class="builder-card builder-details profile-editor" bind:open
  data-pwa-update-blocked={dirty || writing ? '' : undefined}
  data-builder-dirty={dirty ? '' : undefined} data-builder-writing={writing ? '' : undefined}>
  <summary>Modifica profilo</summary>
  {#if open}
    {#if access && !access.canEdit}
      <p class="campaign-muted" role="status">{blockedMessage[access.blockedReason ?? 'unavailable']}</p>
    {/if}
    {#if access?.canEdit || dirty}
      <form class="campaign-form" onsubmit={save} aria-busy={writing}>
        {#if access?.canEdit && blockedFields.length}
          <p class="campaign-muted">I permessi del personaggio bloccano i campi disattivati.</p>
        {/if}
        {#if requiresReview && !conflict}
          <p class="campaign-muted" role="status">La sessione è cambiata. Rivedi le modifiche recuperate prima di salvare.</p>
        {/if}
        {#key resetVersion}
          <fieldset {disabled}>
            <legend>Dati personali</legend>
            <div class="profile-details">
              {#each profileDetails as {key, label} (key)}
                {#if key === 'age' || key === 'height' || key === 'weight'}
                  <ProfileMeasureInput field={key} {label} value={draft[key]} {locale} disabled={fieldDisabled(key)}
                    onChange={(value) => change(key, value)} onValidity={(valid) => { invalidMeasures[key] = !valid; }} />
                {:else if key === 'alignment'}
                  <div class="alignment-field">
                    <label class="shell-field">
                      {label}
                      <select disabled={fieldDisabled(key)} value={showCustomAlignment ? 'custom' : typeof alignment === 'object' ? alignment.code : ''}
                        onchange={(event) => changeAlignment(event.currentTarget.value)}>
                        <option value="">Nessun valore</option>
                        {#each alignmentCodes as code (code)}<option value={code}>{alignmentName(code, locale)}</option>{/each}
                        <option value="custom">Testo personalizzato</option>
                      </select>
                    </label>
                    {#if showCustomAlignment}
                      <label class="shell-field">
                        Testo dell’allineamento
                        <input disabled={fieldDisabled(key)} value={typeof alignment === 'string' ? alignment : ''}
                          oninput={(event) => change('alignment', event.currentTarget.value)} />
                      </label>
                    {/if}
                  </div>
                {:else}
                  <label class="shell-field">
                    {label}
                    <input disabled={fieldDisabled(key)} value={draft[key] ?? ''} oninput={(event) => change(key, event.currentTarget.value)} />
                  </label>
                {/if}
              {/each}
            </div>
          </fieldset>
          <fieldset {disabled}>
            <legend>Descrizione</legend>
            <div class="profile-details">
              {#each profileNotes as {key, label} (key)}
                <label class="shell-field">
                  {label}
                  <textarea disabled={fieldDisabled(key)} rows="3" value={draft[key] ?? ''} oninput={(event) => change(key, event.currentTarget.value)}></textarea>
                </label>
              {/each}
            </div>
            <BackstoryEditor value={draft.backstory ?? ''} disabled={fieldDisabled('backstory')} onChange={(value) => change('backstory', value)} />
          </fieldset>
        {/key}
        {#if validation}
          <p class="campaign-problem" role="alert" id={id + '-validation'}>{validation}</p>
        {/if}
        {#if conflict}
          <p class="campaign-problem" role="alert">Il profilo o la sessione sono cambiati. Puoi usare la versione aggiornata.</p>
        {/if}
        <div class="campaign-actions">
          <button type="submit" class="campaign-primary" disabled={disabled || !hasWritableChanges || invalidMeasure || Boolean(validation) || reading || conflict || requiresReview || Boolean(problem)}
            aria-describedby={validation ? id + '-validation' : undefined}>Salva profilo</button>
          {#if requiresReview && !conflict}
            <button type="button" disabled={disabled || reading} onclick={() => { requiresReview = false; }}>Mantieni modifiche</button>
          {/if}
          {#if dirty}
            <button type="button" disabled={reading || writing} onclick={() => reset(access)}>
              {conflict ? 'Usa il profilo aggiornato' : 'Scarta modifiche'}
            </button>
          {/if}
        </div>
      </form>
    {:else if reading}
      <p class="campaign-muted" role="status">Verifica dei permessi…</p>
    {/if}
    {#if problem}
      <p class="campaign-problem" role="alert">{problem}</p>
      <div class="campaign-actions"><button type="button" disabled={reading || writing} onclick={load}>Riprova</button></div>
    {/if}
    {#if notice}<p class="campaign-feedback" role="status">{notice}</p>{/if}
  {/if}
</details>

<style>
  summary {
    min-block-size: var(--control-min);
  }

  .profile-editor .campaign-form {
    gap: 1rem;
  }

  fieldset {
    display: grid;
    gap: .75rem;
    min-inline-size: 0;
    margin: 0;
    padding: .5rem 0 0;
    border: 0;
  }

  legend {
    padding: 0;
    font-weight: 650;
  }

  .profile-details {
    display: grid;
    align-items: start;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 12rem), 1fr));
    gap: .75rem;
  }

  .alignment-field {
    display: grid;
    gap: .35rem;
    min-inline-size: 0;
  }

  .profile-editor :global(:is(input, select, textarea):disabled) {
    color: var(--muted);
    background: var(--surface);
  }

  textarea {
    min-inline-size: 0;
    inline-size: 100%;
    padding: .55rem .65rem;
    resize: vertical;
    border: 1px solid var(--border-strong);
    border-radius: .4rem;
    color: var(--ink);
    background: var(--bg);
    font: 1rem/1.5 var(--sans);
  }
</style>
