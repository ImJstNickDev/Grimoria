<script lang="ts">
  import { onMount } from 'svelte';
  import { campaignDate } from '../campaigns/api';
  import { latestRequest } from '../campaigns/view';
  import { catalogError, listInstalledReleases } from './api';
  import type { InstalledRelease } from './api';
  import PackImport from './PackImport.svelte';
  import './catalog.css';

  const listRequests = latestRequest();

  let releases = $state<InstalledRelease[]>();
  let refreshing = $state(false);
  let listProblem = $state('');

  async function loadReleases() {
    const request = listRequests.begin();
    refreshing = true;
    listProblem = '';
    try {
      const result = await listInstalledReleases(request.signal);
      if (request.current()) releases = result.releases;
    } catch (error) {
      if (request.current()) listProblem = catalogError(error, 'Impossibile caricare le release.');
    } finally {
      if (request.current()) refreshing = false;
    }
  }

  onMount(() => {
    void loadReleases();
    return listRequests.cancel;
  });

  const count = (amount: number, singular: string, plural: string) =>
    `${amount} ${amount === 1 ? singular : plural}`;

  const statusLabels = {
    installed: 'Installata', referenced: 'Referenziata',
  };
</script>

<div class="catalog admin-catalog">
  <PackImport onInstalled={loadReleases} />

  <section class="catalog-stack" aria-labelledby="admin-catalog-releases">
    <div class="catalog-row">
      <h2 id="admin-catalog-releases">Release installate</h2>
      <button type="button" class="shell-button shell-plain" disabled={refreshing} onclick={loadReleases}>
        {refreshing ? 'Caricamento…' : 'Aggiorna elenco'}
      </button>
    </div>
    {#if listProblem}
      <p class="shell-alert" role="alert">{listProblem}</p>
    {:else if releases?.length === 0}
      <p class="catalog-muted">Nessun pacchetto installato.</p>
    {/if}
    {#if releases?.length}
      <ul class="catalog-list">
        {#each releases as release (release.releaseId)}
          <li class="catalog-stack">
            <div class="catalog-row">
              <strong>{release.name} · {release.version}</strong>
              <span class="catalog-muted" class:referenced={release.status === 'referenced'}>{statusLabels[release.status]}</span>
            </div>
            <p class="catalog-muted">
              <code>{release.packId}</code> · {count(release.entryCount, 'voce', 'voci')} · {count(release.campaignCount, 'campagna', 'campagne')} · {count(release.referenceCount, 'riferimento', 'riferimenti')}
            </p>
            <p class="catalog-muted">Data di installazione <time datetime={release.installedAt}>{campaignDate.format(new Date(release.installedAt))}</time></p>
          </li>
        {/each}
      </ul>
    {/if}
  </section>
</div>

<style>
  .admin-catalog h2 {
    font: clamp(1.7rem, 3.2vw, 2.25rem)/1.07 var(--heading);
  }

  .catalog-muted.referenced {
    color: var(--gold);
  }

  @media (min-width: 52rem) {
    .admin-catalog {
      grid-template-columns: minmax(0, .9fr) minmax(0, 1.1fr);
      align-items: start;
    }
  }
</style>
