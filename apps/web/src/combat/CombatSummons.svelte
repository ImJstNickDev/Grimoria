<script lang="ts">
  import { onMount } from 'svelte';
  import { campaignOverlays } from '../ui/overlay-session';
  import CompanionDialog from '../game/runtime/CompanionDialog.svelte';
  import CombatCommandStatus from './CombatCommandStatus.svelte';
  import { combatError, readSummons, type SummonCast, type SummonItem } from './api';
  import type { Encounter } from './model';
  import type { CombatSession } from './session.svelte';

  let { campaignId, encounter, session }: { campaignId: string; encounter: Encounter; session: CombatSession } = $props();
  let open = $state(false);
  let sources = $state.raw<{ items: SummonItem[]; casts: SummonCast[] }>();
  let error = $state('');
  let selected = $state('');
  let position = $state('');
  let distance = $state<number>();
  let initiative = $state<number>();
  let unoccupied = $state(false);
  let loadedRevision = $state<number>();
  const item = $derived(sources?.items.find(i => i.itemId === selected));
  const cast = $derived(sources?.casts.find(c => c.castId === selected));
  const source = $derived(item ?? cast);
  const busy = $derived(session.busy || session.uncertain);

  onMount(() => campaignOverlays.register(() => { open = false; }));

  $effect(() => {
    if (!open) return;
    const revision = encounter.revision;
    const request = new AbortController();
    void readSummons(campaignId, request.signal).then(result => {
      if (!request.signal.aborted) { sources = result; loadedRevision = revision; error = ''; }
    }).catch(reason => {
      if (!request.signal.aborted) error = combatError(reason, 'Impossibile leggere le fonti di evocazione.');
    });
    return () => request.abort();
  });

  function launch() {
    sources = undefined; error = ''; selected = ''; position = ''; distance = undefined;
    initiative = undefined; unoccupied = false; open = true;
  }

  function name(id: string) {
    return encounter.participants.find(p => p.characterId === id)?.name ?? 'Personaggio';
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!source || distance === undefined || !unoccupied || !position.trim()) return;
    const payload = item ? { kind: 'item', characterId: item.characterId, itemId: item.itemId, itemRevision: item.itemRevision }
      : cast ? { kind: 'cast', castId: cast.castId, castRevision: cast.castRevision } : null;
    if (payload && await session.command('summon', {
      source: payload, placement: { position: position.trim(), distanceFeet: distance, unoccupied },
      initiativeTotal: source.initiative === 'independent' ? initiative : undefined,
    }, loadedRevision, encounter.id)) open = false;
  }

  async function updateItem(command: string, extra: object) {
    if (!item) return;
    await session.command(command, {
      characterId: item.characterId, itemId: item.itemId, itemRevision: item.itemRevision, ...extra,
    }, loadedRevision, encounter.id);
  }
</script>

<button class="shell-button" type="button" disabled={busy} onclick={launch}>Evocazioni</button>
{#if open}
  <CompanionDialog title="Evocazioni" busy={session.busy} onclose={() => open = false}>
    <form class="cb-form" onsubmit={submit}>
      {#if error}<p role="alert">{error}</p>
      {:else if !sources}<p role="status">Caricamento delle fonti…</p>
      {:else if sources.items.length || sources.casts.length}
        <label class="shell-field">Fonte
          <select bind:value={selected} required>
            <option value="">Scegli una fonte</option>
            {#each sources.items as option (option.itemId)}
              <option value={option.itemId}>{option.name} · {name(option.characterId)}</option>
            {/each}
            {#each sources.casts as option (option.castId)}
              <option value={option.castId}>{option.name} · {name(option.characterId)}</option>
            {/each}
          </select>
        </label>
        {#if item?.requiresProperty}
          <button type="button" class="shell-button" disabled={busy} onclick={() => updateItem('attestSummonProperty', { propertyPresent: !item?.propertyPresent })}>
            {item.propertyPresent ? 'Revoca l’attestazione della proprietà' : 'Attesta la proprietà su questo esemplare'}
          </button>
        {/if}
        {#if item?.dawnPending}
          <button type="button" class="shell-button" disabled={busy} onclick={() => updateItem('recoverSummon', { occurrence: (item?.dawnOccurrence ?? 0) + 1 })}>Registra l’alba successiva</button>
        {/if}
        {#if source && item?.ready !== false}
          <label class="shell-field">Posizione <input bind:value={position} maxlength="240" required /></label>
          <label class="shell-field">Distanza in piedi <input type="number" min="0" max={source.rangeFeet} bind:value={distance} required /></label>
          <label><input type="checkbox" bind:checked={unoccupied} required /> Lo spazio è libero e adatto alla creatura</label>
          {#if source.initiative === 'independent'}
            <label class="shell-field">Totale di iniziativa
              <input type="number" bind:value={initiative} required={encounter.phase === 'running'} />
            </label>
          {/if}
          <button type="submit" class="shell-button shell-primary" disabled={busy}>Evoca</button>
        {:else if item}
          <p class="shell-hint">La proprietà è indisponibile. Controlla la sintonia, l’equipaggiamento e le attestazioni richieste.</p>
        {/if}
      {:else}
        <p>Non ci sono lanci risolti o oggetti con proprietà di evocazione nell’incontro.</p>
      {/if}
      <CombatCommandStatus {session} />
    </form>
  </CompanionDialog>
{/if}
