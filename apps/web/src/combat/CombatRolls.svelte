<script lang="ts">
  import { read } from '../narrative/api';
  import type { Roll } from '../narrative/rolls';
  import RollResponse from '../narrative/RollResponse.svelte';
  import { combatError } from './api';

  let { campaignId, rollId, epoch, revision, onUpdate }: {
    campaignId: string; rollId: string; epoch: string; revision: number; onUpdate: () => void;
  } = $props();
  let roll = $state.raw<Roll>();
  let problem = $state('');
  let local = $state(0);
  $effect(() => {
    const id = rollId;
    void revision;
    void local;
    const controller = new AbortController();
    void read<Roll>(campaignId, '/rolls/' + encodeURIComponent(id), controller.signal).then(result => {
      if (!controller.signal.aborted) { roll = result; problem = ''; }
    }).catch(error => {
      if (!controller.signal.aborted) { roll = undefined; problem = combatError(error, 'Impossibile leggere le risposte.'); }
    });
    return () => controller.abort();
  });
</script>

{#if problem}<p class="shell-alert" role="alert">{problem}</p>
{:else if roll}
  <div class="narrative cb-roll-response"><RollResponse {campaignId} {epoch} {roll} isDm
    onUpdate={() => { local++; onUpdate(); }} /></div>
{:else}
  <p class="shell-hint">Caricamento delle risposte…</p>
{/if}
