<script lang="ts">
  import { onDestroy, untrack } from 'svelte';
  import { api } from '../ui/api';
  import { campaignDate, campaignError, campaignPath } from './api';
  import type { AuditEntry, Person } from './api';
  import { latestRequest } from './view';

  let { campaignId, revision, people }: {campaignId: string; revision: number; people: Person[]} = $props();
  let entries = $state<AuditEntry[] | null>(null);
  let loading = $state(false);
  let hasMore = $state(false);
  let problem = $state('');
  const requests = latestRequest();

  const actionLabels = new Map([
    ['campaign.created', 'Campagna creata'],
    ['membership.joined', 'Partecipante ammesso'],
    ['membership.revoked', 'Partecipazione revocata'],
    ['campaign.invite.created', 'Invito creato'],
    ['campaign.invite.revoked', 'Invito revocato'],
    ['session.started', 'Sessione avviata'],
    ['session.ended', 'Sessione chiusa'],
    ['character.name.reveal', 'Nome del personaggio rivelato'],
    ['asset.upload', 'Asset caricato'],
    ['asset.audience', 'Pubblico dell’asset modificato'],
    ['asset.delete', 'Asset eliminato'],
  ]);

  onDestroy(requests.cancel);

  async function load(before?: string) {
    const request = requests.begin();
    if (!before) entries = null;
    loading = true;
    problem = '';
    const query = before ? `?before=${encodeURIComponent(before)}` : '';
    try {
      const page = await api<{entries: AuditEntry[]}>(`${campaignPath(campaignId)}/audit${query}`, {signal: request.signal});
      if (!request.current()) return;
      entries = before ? [...(entries ?? []), ...page.entries] : page.entries;
      hasMore = page.entries.length === 100;
    } catch (error) {
      if (request.current()) problem = campaignError(error, 'Impossibile caricare il registro.');
    } finally {
      if (request.current()) loading = false;
    }
  }

  $effect(() => {
    void revision;
    untrack(() => void load());
  });
</script>

<section class="campaign-panel" aria-label="Registro delle attività della campagna" aria-busy={loading}>
  {#if problem}
    <p class="campaign-problem" role="alert">{problem}</p>
    <button type="button" onclick={() => load()}>Riprova</button>
  {/if}
  {#if entries === null && loading}
    <p class="campaign-muted" role="status">Caricamento registro…</p>
  {:else if entries && entries.length === 0}
    <p class="campaign-muted">Il registro è vuoto.</p>
  {:else if entries}
    <ol class="campaign-records campaign-audit">
      {#each entries as entry (entry.id)}
        <li class="campaign-record">
          <div class="campaign-audit-title">
            <strong>{actionLabels.get(entry.action) ?? entry.action}</strong>
            <time class="campaign-muted" datetime={entry.occurredAt}>{campaignDate.format(new Date(entry.occurredAt))}</time>
          </div>
          <dl class="campaign-audit-details">
            <div><dt>Autore</dt><dd>{people.find(person => person.accountId === entry.actorId)?.accountName ?? entry.actorId}</dd></div>
            <div><dt>Oggetto</dt><dd class="campaign-audit-id">{entry.subjectId}</dd></div>
          </dl>
        </li>
      {/each}
    </ol>
    {#if hasMore}<button type="button" disabled={loading} onclick={() => load(entries?.at(-1)?.id)}>Carica attività precedenti</button>{/if}
  {/if}
</section>
