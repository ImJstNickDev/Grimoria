<script lang="ts">
  import { tick, untrack } from 'svelte';
  import { campaignDate } from '../../campaigns/api';
  import { latestRequest } from '../../campaigns/view';
  import type { EntryRef } from '../../builder/api';
  import Icon from '../../ui/Icon.svelte';
  import CompanionDialog from '../runtime/CompanionDialog.svelte';
  import type { RuntimeResource } from '../runtime-api';
  import Balances from './Balances.svelte';
  import ChoiceForm from './ChoiceForm.svelte';
  import { readRests, restError, restWriter } from './api';
  import { restName, type CharacterRests, type DeclaredRest, type Resolution } from './model';
  let {campaignId, characterId, revision, combatRevision = 0, resources, sourceLabel, onUpdate, inspirationFull, onManageInspiration, view = $bindable(null)}: {
    campaignId:string; characterId:string; revision:number; combatRevision?:number; resources:RuntimeResource[]; sourceLabel:(ref:EntryRef)=>string;
    inspirationFull?:boolean; onManageInspiration?:(resume:()=>void)=>void;
    onUpdate:()=>void; view:CharacterRests|null;
  } = $props();
  const writer = restWriter();
  const requests = latestRequest();
  let selected = $state('');
  let busy = $state(false);
  let loading = $state(false);
  let problem = $state('');
  let feedback = $state('');
  const latest = $derived(view?.pending[0]);
  const pendingCount = $derived(view?.pending.reduce((count, item) => count + item.choices.length, 0) ?? 0);
  const active = $derived(view?.pending.find(item => item.restId === selected));
  async function load() {
    const request = requests.begin();
    loading = true;
    try {
      const current = await readRests(campaignId, characterId, request.signal);
      if (request.current()) view = current;
    } catch (error) {
      if (request.current()) {view = null; problem = restError(error);}
    } finally { if (request.current()) loading = false; }
  }
  $effect(() => {
    void revision; void combatRevision; void campaignId; void characterId;
    untrack(() => void load());
    return requests.cancel;
  });
  async function manageInspiration() {
    if (!active || !onManageInspiration) return;
    const restId = active.restId;
    selected = '';
    await tick();
    onManageInspiration(() => { selected = restId; });
  }
  async function resolve(item: DeclaredRest, id: string, resolution: Resolution) {
    if (busy || loading || !view || !item.choices.some(c => c.id === id && (resolution.kind === 'skip' ? c.canSkip : c.canResolve))) return;
    busy = true; problem = ''; feedback = '';
    try {
      await writer.resolve(campaignId, characterId, view, item.restId, id, resolution);
      feedback = resolution.kind === 'skip' ? 'Scelta saltata.' : 'Scelta registrata.';
      await load();
      onUpdate();
    } catch (error) {problem = restError(error); await load();}
    finally {busy = false;}
  }
</script>

{#if latest}
  <div class="rest-notice">
    <Icon name={latest.kind === 'short' ? 'rest-short' : 'rest-long'} size={22} />
    <div><strong>{restName[latest.kind]}</strong>
      <small>{pendingCount ? 'Scelte in sospeso · ' + pendingCount : 'Recuperi completati'}</small></div>
    <button class="shell-button" type="button" aria-haspopup="dialog" onclick={() => {
      selected = view?.pending.find(item => item.choices.length)?.restId ?? latest!.restId;
      feedback = ''; problem = '';
    }}>Riepilogo del riposo</button>
  </div>
{/if}
{#if problem && !active}<p class="campaign-problem" role="alert">{problem}</p>
  <button type="button" onclick={() => {problem = ''; void load();}}>Ricarica riposi</button>{/if}
{#if active}
  <CompanionDialog title={restName[active.kind]} busy={busy} onclose={() => selected = ''}>
    {#if view && view.pending.length > 1}
      <label>Riposo da consultare
        <select bind:value={selected} disabled={busy}>
          {#each view.pending as item (item.restId)}
            <option value={item.restId}>{restName[item.kind]} · {campaignDate.format(new Date(item.declaredAt))} · {item.choices.length} scelte</option>
          {/each}
        </select>
      </label>
    {/if}
    <p class="campaign-muted">Dichiarato il <time datetime={active.declaredAt}>{campaignDate.format(new Date(active.declaredAt))}</time></p>
    {#if active.overrideReason}<p>Deroga · {active.overrideReason}</p>{/if}
    <h3>Recuperi applicati</h3>
    <Balances changes={active.changes} {resources} />
    {#each active.choices as pending (pending.id)}
      {#if !pending.choice}
        <p>Scelta non più disponibile.</p>
        {#if pending.canSkip}
          <button type="button" class="shell-button" disabled={busy || loading}
            onclick={() => active && resolve(active, pending.id, {kind:'skip'})}>Salta</button>
        {/if}
      {:else}
        <ChoiceForm choice={pending.choice} {resources} {sourceLabel} canResolve={pending.canResolve} canSkip={pending.canSkip}
          {inspirationFull} manageInspiration={onManageInspiration && (pending.canResolve || pending.canSkip) ? manageInspiration : undefined}
          busy={busy || loading} submit={result => active && resolve(active, pending.id, result)} />
      {/if}
    {/each}
    {#if !active.choices.length}<p>Riposo completato.</p>{/if}
    {#if feedback}<p role="status">{feedback}</p>{/if}
    {#if problem}<p class="campaign-problem" role="alert">{problem}</p>{/if}
  </CompanionDialog>
{/if}
<style>
  .rest-notice {display:flex;align-items:center;gap:var(--space-3);flex-wrap:wrap;padding:var(--space-3) 0;border-block-end:1px solid var(--border);margin-block-end:var(--space-3)}
  .rest-notice :global(svg) {color:var(--accent)}
  .rest-notice small {display:block;color:var(--muted)}
  .rest-notice button {margin-inline-start:auto}
  h3 {margin:.75rem 0;font:1.15rem var(--heading)}
</style>
