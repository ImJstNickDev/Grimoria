<script lang="ts">
  import { tick, untrack } from 'svelte';
  import { errorStatus } from '../campaigns/api';
  import { latestRequest } from '../campaigns/view';
  import { readDraft, referenceKey } from './api';
  import type { ArmorMode, Draft } from './api';
  import { addOverride, dmError, readOverrides } from './dm-api';
  import LegacyPrintingOverrides from './LegacyPrintingOverrides.svelte';
  import LanguagePermissions from './LanguagePermissions.svelte';
  import './dm-controls.css';

  let {campaignId, draftId, accountId, revision, isDm, mode, disabled = false, onUpdate, onDecisionUpdate,
    printingPanelScope = $bindable(), languagePanelScope = $bindable()}: {
    campaignId: string;
    draftId: string;
    accountId: string;
    revision: number;
    isDm: boolean;
    mode?: ArmorMode;
    disabled?: boolean;
    onUpdate: (draft: Draft) => void;
    onDecisionUpdate: () => void | Promise<void>;
    printingPanelScope: string | null;
    languagePanelScope: string | null;
  } = $props();

  type OverrideCatalog = Awaited<ReturnType<typeof readOverrides>>;
  let available = $state<OverrideCatalog | null>(null);
  let kind = $state<'feat-prerequisite' | 'armor-class'>('feat-prerequisite');
  let feat = $state<OverrideCatalog['featOptions'][number] | null>(null);
  let value = $state<number | undefined>();
  let reason = $state('');
  let reading = $state(false);
  let writing = $state(false);
  let problem = $state('');
  let notice = $state('');
  let summary = $state<HTMLElement>();
  const requests = latestRequest();
  const selectedKind = $derived(mode === 'automatic' ? kind : 'feat-prerequisite');
  const reasonLength = $derived(Array.from(reason.trim()).length);
  const valid = $derived(reasonLength > 0 && reasonLength <= 1000 && (selectedKind === 'feat-prerequisite' ? feat !== null :
    value !== undefined && Number.isInteger(value) && value >= -2147483648 && value <= 2147483647));

  $effect(() => {
    const id = campaignId;
    const draft = draftId;
    void revision;
    if (isDm) untrack(() => void load(id, draft));
    return () => requests.cancel();
  });

  async function load(id = campaignId, draft = draftId) {
    const request = requests.begin();
    reading = true;
    problem = '';
    available = null;
    feat = null;
    try {
      const current = await readOverrides(id, draft, request.signal);
      if (request.current()) available = current;
    } catch (error) {
      if (request.current()) problem = dmError(error, 'Impossibile leggere le eccezioni del personaggio.');
    } finally {
      if (request.current()) reading = false;
    }
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    if (!isDm || disabled || writing || reading || !valid) return;
    const entry = selectedKind === 'feat-prerequisite' && feat ? {kind: selectedKind, featRef: feat.reference, reason: reason.trim()} as const :
      selectedKind === 'armor-class' && value !== undefined ? {kind: selectedKind, value, reason: reason.trim()} as const : null;
    if (!entry) return;
    writing = true;
    problem = '';
    notice = '';
    try {
      await addOverride(campaignId, draftId, revision, entry);
      reason = '';
      value = undefined;
      feat = null;
      notice = 'Eccezione registrata.';
      onUpdate(await readDraft(campaignId, draftId));
      await tick();
      summary?.focus();
    } catch (error) {
      if (errorStatus(error) === 409) {
        try {
          onUpdate(await readDraft(campaignId, draftId));
        } catch {
          // Keep the original error for the attempted override.
        }
      }
      problem = dmError(error, notice ? 'Eccezione registrata. Riapri la bozza per aggiornarla.' : 'Impossibile registrare l’eccezione.');
    } finally {
      writing = false;
    }
  }
</script>

{#if isDm}
  <section class="campaign-panel dm-controls" aria-labelledby="draft-overrides-heading"
    data-pwa-update-blocked={writing || reason || feat || value !== undefined ? '' : undefined}>
    <h3 id="draft-overrides-heading" tabindex="-1" bind:this={summary}>Eccezioni del Dungeon Master</h3>
    {#if available}
      <form class="campaign-form dm-editor" onsubmit={save}>
        <label for="draft-override-kind">Tipo di eccezione</label>
        <select id="draft-override-kind" bind:value={kind} disabled={disabled || writing}>
          <option value="feat-prerequisite">Deroga al prerequisito di un talento</option>
          {#if mode === 'automatic'}<option value="armor-class">Correzione della Classe Armatura</option>{/if}
        </select>
        {#if selectedKind === 'feat-prerequisite'}
          <label for="draft-override-feat">Talento</label>
          <select id="draft-override-feat" bind:value={feat} disabled={disabled || writing} required>
            <option value={null}>Scegli un talento</option>
            {#each available.featOptions as option (referenceKey(option.reference))}
              <option value={option}>{option.name} · {option.reference.packId}</option>
            {/each}
          </select>
        {:else}
          <label for="draft-override-armor">Classe Armatura corretta</label>
          <input id="draft-override-armor" type="number" step="1" min="-2147483648" max="2147483647" bind:value={value} disabled={disabled || writing} required />
        {/if}
        <label for="draft-override-reason">Motivazione</label>
        <textarea id="draft-override-reason" bind:value={reason} disabled={disabled || writing} required></textarea>
        <button type="submit" class="campaign-primary" disabled={disabled || writing || !valid}>Registra eccezione</button>
      </form>
      {#if available.overrides.length}
        <ul class="dm-review-list" aria-label="Eccezioni registrate">
          {#each available.overrides as entry (entry.id)}
            <li>
              {#if entry.kind === 'armor-class'}
                <strong>Classe Armatura · {entry.value}</strong>
              {:else}
                <strong>{available.featOptions.find(option =>
                  referenceKey(option.reference) === referenceKey(entry.featRef))?.name ?? 'Talento · revisione storica'}</strong>
              {/if}
              <small>{entry.reason}</small>
            </li>
          {/each}
        </ul>
      {/if}
    {:else if reading}
      <p class="campaign-muted" role="status">Caricamento delle eccezioni…</p>
    {:else if problem}
      <div class="campaign-actions"><button type="button" onclick={() => load()}>Riprova</button></div>
    {/if}
    {#if problem}<p class="campaign-problem" role="alert">{problem}</p>{/if}
    {#if notice}<p class="campaign-feedback" role="status">{notice}</p>{/if}
    <LegacyPrintingOverrides {campaignId} {accountId} scope={{kind:'draft', id:draftId}} {revision} {disabled}
      bind:openScope={printingPanelScope}
      onUpdate={onDecisionUpdate} />
    <LanguagePermissions {campaignId} {draftId} {accountId} {revision} {disabled}
      bind:openScope={languagePanelScope} onUpdate={onDecisionUpdate} />
  </section>
{/if}
