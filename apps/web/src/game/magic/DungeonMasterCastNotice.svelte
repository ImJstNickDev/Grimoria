<script lang="ts">
  import { errorMessage } from '../../ui/api';
  import { readDungeonMasterCasts, type CastRecord } from './api';
  import ApplyCastEffect from './ApplyCastEffect.svelte';
  import ApplyCastHealth from './ApplyCastHealth.svelte';
  import CastAttackDefense from './CastAttackDefense.svelte';
  import CastSummary from './CastSummary.svelte';

  let {campaignId, castId, revision}: {campaignId: string; castId: string; revision: number} = $props();
  let cast = $state<CastRecord | undefined>();
  let error = $state('');
  let loading = $state(true);
  const canApply = $derived(cast?.targetDisposition === undefined || cast.targetDisposition === 'eligible');
  const canDecideHealth = $derived(canApply && cast?.result?.entries?.some(result => result.kind === 'damage' || result.kind === 'healing'));

  $effect(() => {
    const path = campaignId;
    const id = castId;
    void revision;
    const controller = new AbortController();
    loading = true;
    void readDungeonMasterCasts(path, controller.signal).then(result => {
      if (!controller.signal.aborted) {
        cast = result.casts.find(item => item.id === id);
        error = '';
      }
    }).catch(cause => {
      if (!controller.signal.aborted) {
        cast = undefined;
        error = errorMessage(cause, 'Riepilogo del lancio non disponibile.');
      }
    }).finally(() => { if (!controller.signal.aborted) loading = false; });
    return () => controller.abort();
  });
</script>

{#if cast}
  <p class="caster">{cast.characterName}</p>
  <h3>{cast.preview.option.spellName}</h3>
  <CastSummary preview={cast.preview} record={cast} presentation={canDecideHealth ? 'ledger' : 'full'} />
  {#if !canApply}
    <p class="help">{cast.targetDisposition === 'spent' ? 'L’uso su questa creatura è già stato consumato.' : 'La creatura non è un bersaglio valido per questa fonte.'}</p>
  {/if}
  {#if canApply && cast.status === 'confirmed' && !cast.result}
    <CastAttackDefense {campaignId} {castId} revision={revision + cast.intentRevision} />
  {/if}
  {#if canDecideHealth}
    {#key cast.id}
      <ApplyCastHealth {campaignId} castId={cast.id} revision={revision + cast.intentRevision} />
    {/key}
  {/if}
  {#if canApply && cast.preview.option.appliesEffect && (cast.status === 'confirmed' || cast.status === 'resolved')}
    <ApplyCastEffect {campaignId} {castId} revision={revision + cast.intentRevision} />
  {/if}
  {#if canApply && cast.status === 'confirmed' && !cast.result}<p class="help">Risultato fisico da comunicare.</p>{/if}
  {#if cast.status === 'announced'}<p class="help">Lancio annunciato. Valuta al tavolo le opportunità di reazione.</p>{/if}
  {#if cast.status === 'casting'}<p class="help">Lancio in corso. Il costo si registra al completamento.</p>{/if}
{:else if error}
  <p class="campaign-problem" role="alert">{error}</p>
{:else if loading}
  <p role="status">Apertura del riepilogo…</p>
{:else}
  <p>Questo lancio non è più disponibile.</p>
{/if}

<style>
  .caster{margin:0;color:var(--accent);font-weight:620;font-size:var(--label-size)}
  h3{margin:.12rem 0 .85rem;font:1.55rem/1.16 var(--heading)}
  .help{margin:.65rem 0 0;color:var(--muted)}
</style>
