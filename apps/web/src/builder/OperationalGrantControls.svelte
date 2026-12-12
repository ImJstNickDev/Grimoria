<script lang="ts">
  import { untrack } from 'svelte';
  import { dmError, readOperationalGrants, setOperationalGrant } from './dm-api';
  import type { OperationalGrant, OperationalGrants } from './dm-api';

  let {campaignId, characterId, revision, onUpdate}: {
    campaignId: string; characterId: string; revision: number; onUpdate: () => void;
  } = $props();
  let open = $state(false);
  let page = $state<OperationalGrants>();
  let reading = $state(false);
  let writing = $state(false);
  let problem = $state('');
  let epoch = $state(0);

  $effect(() => {
    const campaign = campaignId;
    const character = characterId;
    const visible = open;
    const version = revision;
    const reload = epoch;
    if (!visible) return;
    const request = new AbortController();
    untrack(() => void load(campaign, character, version, reload, request.signal));
    return () => request.abort();
  });

  async function load(campaign: string, character: string, version: number, reload: number, signal: AbortSignal) {
    reading = true;
    problem = '';
    page = undefined;
    try {
      const current = await readOperationalGrants(campaign, character, signal);
      if (!signal.aborted && version === revision && reload === epoch) page = current;
    } catch (error) {
      if (!signal.aborted) problem = dmError(error, 'Impossibile leggere le concessioni riservate.');
    } finally {
      if (!signal.aborted) reading = false;
    }
  }

  async function change(grant: OperationalGrant) {
    if (!page || reading || writing || (!grant.revealed && !grant.available)) return;
    const campaign = campaignId;
    const character = characterId;
    writing = true;
    problem = '';
    try {
      await setOperationalGrant(campaign, character, page, grant);
      if (campaign === campaignId && character === characterId) {
        epoch++;
        onUpdate();
      }
    } catch (error) {
      if (campaign === campaignId && character === characterId) {
        problem = dmError(error, 'Impossibile aggiornare la concessione.');
      }
    } finally {
      writing = false;
    }
  }
</script>

<details class="campaign-panel dm-controls" bind:open>
  <summary>Concessioni riservate</summary>
  {#if reading}
    <p role="status">Caricamento delle concessioni…</p>
  {:else if page?.grants.length}
    <ul class="campaign-list">
      {#each page.grants as grant (`${grant.source.releaseId}/${grant.source.entryId}/${grant.path}/${grant.target.releaseId}/${grant.target.entryId}`)}
        <li>
          <strong>{grant.targetName}</strong> · {grant.sourceName}
          {#if grant.sourceLevel} · Livello {grant.sourceLevel}{/if}
          {#if grant.grantNumber && page.grants.some(other => other !== grant && other.source.entryId === grant.source.entryId && other.target.entryId === grant.target.entryId && other.sourceLevel === grant.sourceLevel)}
            · Concessione {grant.grantNumber}
          {/if}
          <button type="button" disabled={writing || (!grant.revealed && !grant.available)} onclick={() => change(grant)}>
            {grant.revealed ? 'Revoca divulgazione' : 'Rivela al giocatore'}
          </button>
        </li>
      {/each}
    </ul>
  {:else if page}
    <p class="campaign-muted">Nessuna concessione riservata per la scheda.</p>
  {/if}
  {#if problem}<p class="campaign-problem" role="alert">{problem}</p>{/if}
</details>
