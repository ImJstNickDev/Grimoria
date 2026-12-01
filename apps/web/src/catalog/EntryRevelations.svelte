<script lang="ts">
  import { tick } from 'svelte';
  import { campaignPath } from '../campaigns/api';
  import type { People, Person } from '../campaigns/api';
  import { latestRequest } from '../campaigns/view';
  import { api } from '../ui/api';
  import { catalogError } from './api';

  let { campaignId, entryId, releaseId }: { campaignId: string; entryId: string; releaseId: string } = $props();

  let members = $state<Person[]>();
  let accountIds = $state<string[]>([]);
  let selected = $state('');
  let busy = $state(false);
  let retry = $state(0);
  let loadProblem = $state('');
  let problem = $state('');
  let notice = $state('');
  let recipientPicker = $state<HTMLSelectElement>();
  let noticeElement = $state<HTMLParagraphElement>();
  const loadRequests = latestRequest();
  const writeRequests = latestRequest();

  const base = $derived(campaignPath(campaignId));
  const path = $derived(`${base}/catalog/entries/${encodeURIComponent(entryId)}/revelations`);
  const query = $derived(new URLSearchParams({ releaseId }).toString());
  const revealed = $derived((members ?? []).filter(member => accountIds.includes(member.accountId)));
  const candidates = $derived((members ?? []).filter(member => member.role === 'player' && !accountIds.includes(member.accountId)));

  const name = (member: Person) => member.accountName ?? member.displayName;

  async function load(membersPath: string, revelationsPath: string) {
    const request = loadRequests.begin();
    members = undefined;
    accountIds = [];
    selected = '';
    loadProblem = '';
    try {
      const [people, grants] = await Promise.all([
        api<People>(membersPath, { signal: request.signal }),
        api<{ accountIds: string[] }>(revelationsPath, { signal: request.signal }),
      ]);
      if (!request.current()) return;
      members = people.people;
      accountIds = grants.accountIds;
    } catch (error) {
      if (request.current()) loadProblem = catalogError(error, 'Impossibile caricare le rivelazioni.');
    }
  }

  async function update(member: Person, grant: boolean) {
    if (busy) return;
    const request = writeRequests.begin();
    busy = true;
    notice = '';
    problem = '';
    try {
      await api(`${path}/${encodeURIComponent(member.accountId)}?${query}`, {
        method: grant ? 'PUT' : 'DELETE',
        body: grant ? {} : undefined,
        signal: request.signal,
      });
      if (!request.current()) return;
      accountIds = grant ? [...accountIds, member.accountId] : accountIds.filter(id => id !== member.accountId);
      selected = '';
      notice = grant ? `Voce rivelata a ${name(member)}.` : `Rivelazione revocata per ${name(member)}.`;
      busy = false;
      await tick();
      if (request.current()) (recipientPicker ?? noticeElement)?.focus();
    } catch (error) {
      if (request.current()) problem = catalogError(error, 'Impossibile aggiornare la rivelazione.');
    } finally {
      if (request.current()) busy = false;
    }
  }

  function reveal(event: SubmitEvent) {
    event.preventDefault();
    const recipient = candidates.find(member => member.accountId === selected);
    if (recipient) void update(recipient, true);
  }

  $effect(() => {
    void retry;
    void load(`${base}/people`, `${path}?${query}`);
    return loadRequests.cancel;
  });
  $effect(() => () => writeRequests.cancel());
</script>

<section class="catalog-stack catalog-revelations" aria-labelledby="entry-revelations-heading"
  data-pwa-update-blocked={busy ? '' : undefined}>
  <h4 id="entry-revelations-heading">Rivelazioni della voce</h4>
  {#if loadProblem}
    <p class="shell-alert" role="alert">{loadProblem}</p>
    <div class="catalog-actions"><button type="button" class="shell-button" onclick={() => { retry += 1; }}>Riprova</button></div>
  {:else if !members}
    <p class="catalog-muted" role="status">Caricamento dei partecipanti…</p>
  {:else}
    {#if candidates.length}
      <form class="catalog-revelation-form" onsubmit={reveal}>
        <label class="shell-field">
          Partecipante
          <select bind:this={recipientPicker} bind:value={selected} disabled={busy} required>
            <option value="">Scegli un partecipante</option>
            {#each candidates as member (member.accountId)}
              <option value={member.accountId}>{name(member)}</option>
            {/each}
          </select>
        </label>
        <button type="submit" class="shell-button shell-primary" disabled={busy || !selected}>Rivela voce</button>
      </form>
    {/if}
    {#if revealed.length}
      <ul class="catalog-list" aria-label="Partecipanti che possono consultare la voce">
        {#each revealed as member (member.accountId)}
          <li class="catalog-row">
            <span>{name(member)}</span>
            <button type="button" class="shell-button" aria-label={`Revoca rivelazione a ${name(member)}`}
              disabled={busy} onclick={() => update(member, false)}>Revoca rivelazione</button>
          </li>
        {/each}
      </ul>
    {:else}
      <p class="catalog-muted">Nessuna rivelazione attiva.</p>
    {/if}
    {#if problem}<p class="shell-alert" role="alert">{problem}</p>{/if}
    {#if notice}<p class="catalog-positive" role="status" tabindex="-1" bind:this={noticeElement}>{notice}</p>{/if}
  {/if}
</section>

<style>
  .catalog-revelations {
    border-block-start: 1px solid var(--border);
    padding-block-start: .8rem;
  }

  .catalog-revelation-form {
    display: flex;
    flex-wrap: wrap;
    align-items: end;
    gap: .55rem;
  }

  .catalog-revelation-form .shell-field {
    flex: 1 1 13rem;
    max-width: 22rem;
  }
</style>
