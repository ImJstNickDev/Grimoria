<script lang="ts">
  import type { EntryRef } from '../builder/api';
  import { api } from '../ui/api';
  import { commandWriter, message, narrativePath } from './api';

  type Candidate = {
    characterId: string; name: string; revision: number;
    turn: { encounter: string; visit: number };
    pool: { source: EntryRef; name: string; results: number[] };
  };
  type Options = { candidates: Candidate[]; sessionId?: string; unavailableReason?: string };

  let { campaignId, epoch, rollId, targetId, targetRevision, onUpdate }: {
    campaignId: string; epoch: string; rollId: string; targetId: string;
    targetRevision: number; onUpdate: () => void;
  } = $props();

  let options = $state<Options>();
  let selected = $state('');
  let holderChose = $state(false);
  let beforeRoll = $state(false);
  let seesRoller = $state(false);
  let busy = $state(false);
  let error = $state('');
  const route = $derived('/rolls/' + rollId + '/' + targetId);
  const write = commandWriter();
  const choices = $derived(options?.candidates.flatMap(candidate =>
    candidate.pool.results.map((natural, index) => ({ candidate, natural, index }))) ?? []);
  const choice = $derived(selected ? choices[Number(selected)] : undefined);

  async function load() {
    busy = true;
    error = '';
    selected = '';
    holderChose = beforeRoll = seesRoller = false;
    try {
      options = await api<Options>(narrativePath(campaignId) + route + '/d20-substitutions');
    } catch (e) {
      error = message(e);
    } finally {
      busy = false;
    }
  }

  async function substitute(event: SubmitEvent) {
    event.preventDefault();
    if (busy || !choice || !options?.sessionId || !holderChose || !beforeRoll
      || (choice.candidate.characterId !== targetId && !seesRoller)) return;
    busy = true;
    error = '';
    try {
      await write(campaignId, route, 'PUT', epoch, {
        expectedRevision: targetRevision,
        action: 'substituteD20',
        substitution: {
          characterId: choice.candidate.characterId,
          source: choice.candidate.pool.source,
          poolIndex: choice.index,
          expectedSourceRevision: choice.candidate.revision,
          expectedSessionId: options.sessionId,
          expectedTurn: choice.candidate.turn,
          holderChose,
          beforeRoll,
          seesRoller,
        },
      });
      options = undefined;
      onUpdate();
    } catch (e) {
      error = message(e);
      onUpdate();
    } finally {
      busy = false;
    }
  }
</script>

{#if options}
  {#if choices.length}
    <form class="n-answer" onsubmit={substitute}>
      <label>
        Titolare e risultato registrato
        <select bind:value={selected} disabled={busy} onchange={() => {
          holderChose = beforeRoll = seesRoller = false;
        }}>
          <option value="">Scegli un d20</option>
          {#each choices as item, index (index)}
            <option value={String(index)}>{item.candidate.name} · {item.candidate.pool.name} · {item.natural}</option>
          {/each}
        </select>
      </label>
      {#if choice}
        <label><input type="checkbox" bind:checked={holderChose} disabled={busy} /> Il titolare ha scelto questo risultato</label>
        <label><input type="checkbox" bind:checked={beforeRoll} disabled={busy} /> Il d20 della richiesta deve ancora essere tirato</label>
        {#if choice.candidate.characterId !== targetId}
          <label><input type="checkbox" bind:checked={seesRoller} disabled={busy} /> Il titolare vede chi effettua il tiro</label>
        {/if}
      {/if}
      <div class="n-actions">
        <button type="submit" class="n-primary" disabled={busy || !choice || !holderChose || !beforeRoll
          || (choice.candidate.characterId !== targetId && !seesRoller)}>Usa il d20 registrato</button>
        <button type="button" disabled={busy} onclick={() => options = undefined}>Annulla scelta</button>
      </div>
    </form>
  {:else}
    <p>{options.unavailableReason ?? 'Nessun d20 disponibile per questa richiesta nel turno attuale.'}</p>
  {/if}
{/if}
{#if !options || !choices.length || error}
  <div class="n-actions">
    <button type="button" disabled={busy} onclick={load}>{options ? 'Aggiorna i d20 disponibili' : 'Sostituisci d20'}</button>
  </div>
{/if}
{#if error}<p role="alert">{error}</p>{/if}
