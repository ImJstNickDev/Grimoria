<script lang="ts">
  import { untrack } from 'svelte';
  import { errorStatus } from '../campaigns/api';
  import { latestRequest } from '../campaigns/view';
  import { referenceKey } from './api';
  import { changeLegacyPrinting, dmError, readLegacyPrintings } from './dm-api';
  import type { LegacyPrintingOperation, LegacyPrintingPage, LegacyPrintingScope } from './dm-api';

  let {campaignId, accountId, scope, revision, disabled = false, onUpdate, openScope = $bindable()}: {
    campaignId: string;
    accountId: string;
    scope: LegacyPrintingScope;
    revision: number;
    disabled?: boolean;
    onUpdate: () => void | Promise<void>;
    openScope: string | null;
  } = $props();

  const uid = $props.id();
  const requests = latestRequest();
  let page = $state<LegacyPrintingPage | null>(null);
  let pageScope = $state('');
  let choice = $state('');
  let reason = $state('');
  let reading = $state(false);
  let writing = $state(false);
  let problem = $state('');
  let notice = $state('');
  const scopeKey = $derived(`${campaignId}/${accountId}/${scope.kind}/${scope.id}/${scope.kind === 'advancement' ? scope.window : ''}`);
  const open = $derived(openScope === scopeKey);
  const visible = $derived(pageScope === scopeKey ? page : null);
  const busy = $derived(disabled || reading || writing || visible?.revision !== revision);
  const selected = $derived(visible?.printings.find(option => referenceKey(option.reference) === choice));
  const valid = $derived(Boolean(selected && reason.trim() && Array.from(reason.trim()).length <= 1000));

  $effect(() => {
    void scopeKey;
    void revision;
    if (open) untrack(() => void load());
    return () => requests.cancel();
  });

  async function load() {
    const request = requests.begin();
    const expectedScope = scopeKey;
    if (pageScope !== expectedScope) {
      choice = '';
      reason = '';
      notice = '';
    }
    reading = true;
    problem = '';
    try {
      const current = await readLegacyPrintings(campaignId, scope, request.signal);
      if (request.current() && scopeKey === expectedScope) {
        page = current;
        pageScope = expectedScope;
      }
    } catch (error) {
      if (request.current() && scopeKey === expectedScope) {
        if ([401, 403, 404].includes(errorStatus(error) ?? 0)) {
          page = null;
          choice = '';
          reason = '';
        }
        problem = dmError(error, 'Impossibile leggere le deroghe di stampa.');
      }
    } finally {
      if (request.current()) reading = false;
    }
  }

  async function change(operation: LegacyPrintingOperation) {
    if (busy || !visible) return;
    const expectedScope = scopeKey;
    requests.cancel();
    writing = true;
    problem = '';
    notice = '';
    try {
      const current = await changeLegacyPrinting(campaignId, scope, visible, operation);
      if (scopeKey !== expectedScope) return;
      page = current;
      choice = '';
      reason = '';
      notice = operation.kind === 'authorize' ? 'Revisione autorizzata.' : 'Autorizzazione revocata.';
      await onUpdate();
    } catch (error) {
      if (scopeKey !== expectedScope) return;
      if (errorStatus(error) === 409) {
        try { await onUpdate(); } catch { /* The stale-context response remains visible. */ }
        if (scopeKey !== expectedScope) return;
        await load();
      } else if ([401, 403, 404].includes(errorStatus(error) ?? 0)) {
        page = null;
        choice = '';
        reason = '';
      }
      if (scopeKey === expectedScope) problem = dmError(error, 'Impossibile aggiornare la deroga di stampa.');
    } finally {
      writing = false;
    }
  }

  function authorize(event: SubmitEvent) {
    event.preventDefault();
    if (selected && valid) void change({kind: 'authorize', reference: selected.reference, reason: reason.trim()});
  }
</script>

<details class="builder-card builder-details" {open} ontoggle={event => {
  if (event.currentTarget.open) openScope = scopeKey;
  else if (open) openScope = null;
}} data-pwa-update-blocked={writing || reason ? '' : undefined}>
  <summary>Deroghe di stampa dei talenti 2014</summary>
  {#if open}
    {#if visible?.enabled && visible.printings.length}
      <form class="campaign-form dm-editor" onsubmit={authorize}>
        <label for={uid + '-printing'}>Revisione del talento</label>
        <select id={uid + '-printing'} bind:value={choice} disabled={busy} required>
          <option value="">Scegli una revisione</option>
          {#each visible.printings as printing (printing.releaseId + referenceKey(printing.reference))}
            <option value={referenceKey(printing.reference)}>{printing.name} · {printing.edition} · {printing.reference.packId} {printing.reference.packVersion} r{printing.reference.revision}</option>
          {/each}
        </select>
        <label for={uid + '-reason'}>Motivazione</label>
        <textarea id={uid + '-reason'} bind:value={reason} disabled={busy} required></textarea>
        <button type="submit" class="campaign-primary" disabled={busy || !valid}>Autorizza revisione</button>
      </form>
    {:else if visible?.enabled}
      <p class="campaign-muted">{visible.classPlanRequired
        ? 'Scegli e salva le classi della bozza per vedere le stampe alternative.'
        : 'Nessuna stampa alternativa da autorizzare per le scelte di classe disponibili.'}</p>
    {:else if visible}
      <p class="campaign-muted">Attiva l’alternativa dei talenti per i livelli di classe della stampa 2014 nelle impostazioni della campagna.</p>
    {:else if reading}
      <p class="campaign-muted" role="status">Caricamento delle deroghe…</p>
    {:else if problem}
      <button type="button" class="shell-button" onclick={load}>Riprova</button>
    {/if}
    {#if visible?.decisions.length}
      <ul class="dm-review-list" aria-label="Deroghe di stampa registrate">
        {#each visible.decisions as decision (decision.id)}
          <li>
            <strong>{decision.name ?? decision.reference.entryId} · r{decision.reference.revision}</strong>
            <small>{decision.reason}</small>
            {#if decision.revoked}
              <span class="campaign-muted">Revocata</span>
            {:else}
              <button type="button" class="shell-button" disabled={busy}
                onclick={() => change({kind: 'revoke', id: decision.id})}>Revoca</button>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
    {#if problem}<p class="campaign-problem" role="alert">{problem}</p>{/if}
    {#if notice}<p class="campaign-feedback" role="status">{notice}</p>{/if}
  {/if}
</details>
