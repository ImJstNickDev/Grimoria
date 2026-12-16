<script lang="ts">
  import { untrack } from 'svelte';
  import { errorStatus } from '../campaigns/api';
  import { latestRequest } from '../campaigns/view';
  import { changeLanguagePermission, dmError, readLanguagePermissions } from './dm-api';
  import type { LanguagePermissionOperation, LanguagePermissionPage } from './dm-api';

  let {campaignId, draftId, accountId, revision, disabled = false, onUpdate, openScope = $bindable()}: {
    campaignId: string;
    draftId: string;
    accountId: string;
    revision: number;
    disabled?: boolean;
    onUpdate: () => void | Promise<void>;
    openScope: string | null;
  } = $props();

  const uid = $props.id();
  const requests = latestRequest();
  let page = $state<LanguagePermissionPage | null>(null);
  let pageScope = $state('');
  let choice = $state('');
  let reason = $state('');
  let reading = $state(false);
  let writing = $state(false);
  let problem = $state('');
  let notice = $state('');
  const scope = $derived(`${campaignId}/${accountId}/${draftId}`);
  const open = $derived(openScope === scope);
  const visible = $derived(pageScope === scope ? page : null);
  const grants = $derived(new Set(visible?.decisions.filter(decision => !decision.revoked).map(key)));
  const candidates = $derived(visible?.candidates.filter(candidate => !grants.has(key(candidate))) ?? []);
  const selected = $derived(candidates.find(candidate => key(candidate) === choice));
  const busy = $derived(disabled || reading || writing || visible?.revision !== revision);
  const reasonLength = $derived(Array.from(reason.trim()).length);

  function key(pin: LanguagePermissionPage['candidates'][number] | LanguagePermissionPage['decisions'][number]) {
    return JSON.stringify([pin.sourceReleaseId, pin.languageReleaseId, pin.permission.choiceId, pin.permission.optionId]);
  }

  $effect(() => {
    void scope;
    void revision;
    if (open) untrack(() => void load());
    return () => requests.cancel();
  });

  async function load() {
    const request = requests.begin();
    const previous = scope;
    if (pageScope !== previous) {
      choice = '';
      reason = '';
      notice = '';
    }
    reading = true;
    problem = '';
    try {
      const current = await readLanguagePermissions(campaignId, draftId, request.signal);
      if (request.current() && scope === previous) {
        page = current;
        pageScope = previous;
      }
    } catch (error) {
      if (request.current() && scope === previous) {
        if ([401, 403, 404].includes(errorStatus(error) ?? 0)) {
          page = null;
          choice = '';
          reason = '';
        }
        problem = dmError(error, 'Impossibile leggere i permessi linguistici.');
      }
    } finally {
      if (request.current()) reading = false;
    }
  }

  async function change(operation: LanguagePermissionOperation) {
    if (busy || !visible) return;
    const previous = scope;
    requests.cancel();
    writing = true;
    problem = '';
    notice = '';
    try {
      const current = await changeLanguagePermission(campaignId, draftId, visible, operation);
      if (scope !== previous) return;
      page = current;
      if (operation.kind === 'authorize') {
        choice = '';
        reason = '';
        notice = 'Lingua disponibile nelle scelte del giocatore.';
      } else {
        notice = 'Permesso revocato.';
      }
      await onUpdate();
    } catch (error) {
      if (scope !== previous) return;
      const status = errorStatus(error) ?? 0;
      if (status === 409) {
        try { await onUpdate(); } catch { /* The conflict remains visible in this panel. */ }
        if (scope !== previous) return;
        await load();
      } else if ([401, 403, 404].includes(status)) {
        page = null;
        choice = '';
        reason = '';
      }
      if (scope === previous) problem = dmError(error, 'Impossibile aggiornare il permesso linguistico.');
    } finally {
      writing = false;
    }
  }

  function authorize(event: SubmitEvent) {
    event.preventDefault();
    if (!selected || reasonLength < 1 || reasonLength > 1000) return;
    const {permission, sourceReleaseId, languageReleaseId} = selected;
    void change({kind: 'authorize', permission, sourceReleaseId, languageReleaseId, reason: reason.trim()});
  }
</script>

<details class="builder-card builder-details" {open} ontoggle={event => {
  if (event.currentTarget.open) openScope = scope;
  else if (open) openScope = null;
}} data-pwa-update-blocked={writing || reason ? '' : undefined}>
  <summary>Permessi linguistici della bozza</summary>
  {#if open}
    {#if candidates.length}
      <form class="campaign-form dm-editor" onsubmit={authorize}>
        <label for={uid + '-language'}>Lingua e scelta</label>
        <select id={uid + '-language'} bind:value={choice} disabled={busy} required>
          <option value="">Scegli una lingua</option>
          {#each candidates as candidate (key(candidate))}
            <option value={key(candidate)}>{candidate.languageName} · {candidate.choiceName}</option>
          {/each}
        </select>
        <label for={uid + '-reason'}>Motivazione riservata al Dungeon Master</label>
        <textarea id={uid + '-reason'} bind:value={reason} disabled={busy} required></textarea>
        <button type="submit" class="campaign-primary" disabled={busy || !selected || reasonLength < 1 || reasonLength > 1000}>
          Autorizza lingua
        </button>
      </form>
    {:else if reading && !visible}
      <p class="campaign-muted" role="status">Caricamento dei permessi…</p>
    {:else if visible && !visible.decisions.length}
      <p class="campaign-muted">Le scelte salvate della bozza non richiedono permessi linguistici.</p>
    {/if}
    {#if visible?.decisions.length}
      <ul class="dm-review-list" aria-label="Permessi linguistici registrati">
        {#each visible.decisions as decision (decision.id)}
          {@const option = visible.candidates.find(candidate => key(candidate) === key(decision))}
          <li>
            <strong>{option ? `${option.languageName} · ${option.choiceName}` : 'Lingua non disponibile nella scelta attuale'}</strong>
            <small>{decision.reason}</small>
            {#if decision.revoked}
              <span class="campaign-muted">Revocato</span>
            {:else}
              <button type="button" class="shell-button" disabled={busy}
                onclick={() => change({kind: 'revoke', id: decision.id})}>Revoca</button>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
    {#if problem}
      <p class="campaign-problem" role="alert">{problem}</p>
      {#if !visible}<button type="button" class="shell-button" onclick={load}>Riprova</button>{/if}
    {/if}
    {#if notice}<p class="campaign-feedback" role="status">{notice}</p>{/if}
  {/if}
</details>
