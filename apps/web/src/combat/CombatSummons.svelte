<script lang="ts">
  import { onMount } from 'svelte';
  import { campaignOverlays } from '../ui/overlay-session';
  import { damageTypes, type DamageType } from '../game/hp-model';
  import CompanionDialog from '../game/runtime/CompanionDialog.svelte';
  import CombatCommandStatus from './CombatCommandStatus.svelte';
  import { combatError, readSummons, type ParkedSummon, type SummonCast, type SummonItem } from './api';
  import type { Encounter } from './model';
  import type { CombatSession } from './session.svelte';

  let { campaignId, encounter, session, combatRevision, catalogRevision }: {
    campaignId: string; encounter?: Encounter; session: CombatSession; combatRevision: number; catalogRevision: number;
  } = $props();
  let open = $state(false);
  let sources = $state.raw<{ items: SummonItem[]; casts: SummonCast[]; parked?: ParkedSummon[] }>();
  let error = $state('');
  let selected = $state('');
  let position = $state('');
  let distance = $state<number>();
  let initiative = $state<number>();
  let elapsedMinutes = $state<number>();
  let unoccupied = $state(false);
  let visibleToCaster = $state(false);
  let heldAtTable = $state(false);
  let sharedResistance = $state<Exclude<DamageType, 'generic'> | ''>('');
  let loadedRevision = $state<number>();
  const item = $derived(sources?.items.find(i => i.itemId === selected));
  const cast = $derived(sources?.casts.find(c => c.castId === selected));
  const parked = $derived(sources?.parked?.find(c => c.summonId === selected));
  const source = $derived(item ?? cast);
  const busy = $derived(session.busy || session.uncertain);

  onMount(() => campaignOverlays.register(() => { open = false; }));

  $effect(() => {
    if (!open) return;
    void combatRevision;
    void catalogRevision;
    const revision = encounter?.revision;
    const request = new AbortController();
    void readSummons(campaignId, request.signal).then(result => {
      if (request.signal.aborted) return;
      if (selected && !result.items.some(item => item.itemId === selected)
        && !result.casts.some(cast => cast.castId === selected)
        && !result.parked?.some(summon => summon.summonId === selected)) {
        selected = '';
        resetPlacement();
      }
      const old = sources?.items.find(option => option.itemId === selected);
      const current = result.items.find(option => option.itemId === selected);
      if (old?.itemRevision !== current?.itemRevision || old?.holding !== current?.holding
        || old?.provider?.releaseId !== current?.provider?.releaseId) heldAtTable = false;
      sources = result;
      loadedRevision = revision;
      error = '';
    }).catch(reason => {
      if (!request.signal.aborted) error = combatError(reason, 'Impossibile leggere le fonti di evocazione.');
    });
    return () => request.abort();
  });

  function resetPlacement() {
    position = ''; distance = undefined; initiative = undefined; elapsedMinutes = undefined;
    unoccupied = false; visibleToCaster = false; heldAtTable = false; sharedResistance = '';
  }

  function launch() {
    sources = undefined; error = ''; selected = ''; resetPlacement(); open = true;
  }

  function name(id: string) {
    return encounter?.participants.find(p => p.characterId === id)?.name ?? 'Personaggio';
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!encounter || !unoccupied || !position.trim()) return;
    if (parked) {
      if (await session.command('restoreSummon', {
        summonId: parked.summonId, elapsedMinutes: parked.remainingRounds === null ? undefined : elapsedMinutes,
        position: position.trim(), unoccupied, initiativeTotal: parked.initiative === 'independent' ? initiative : undefined,
      }, loadedRevision, encounter.id)) open = false;
      return;
    }
    if (!source || distance === undefined || (source.requiresVisibleSpace && !visibleToCaster)
      || item?.ready === false || (item?.holding === 'unobserved' && !heldAtTable)) return;
    if (cast?.sharedResistanceTypes && (!sharedResistance || !cast.sharedResistanceTypes.includes(sharedResistance))) return;
    const payload = item ? { kind: 'item', characterId: item.characterId, itemId: item.itemId, itemRevision: item.itemRevision,
      expectedProvider: item.provider ?? undefined }
      : cast ? { kind: 'cast', castId: cast.castId, castRevision: cast.castRevision } : null;
    if (payload && await session.command('summon', {
      source: payload, placement: { position: position.trim(), distanceFeet: distance, unoccupied,
        visibleToCaster: source.requiresVisibleSpace ? visibleToCaster : undefined },
      sharedResistance: cast?.sharedResistanceTypes && sharedResistance ? sharedResistance : undefined,
      initiativeTotal: source.initiative === 'independent' ? initiative : undefined,
      heldAtTable: item?.holding === 'unobserved' ? heldAtTable : undefined,
    }, loadedRevision, encounter.id)) open = false;
  }

  async function updateItem(command: string, extra: object) {
    if (!item || !encounter) return;
    await session.command(command, {
      characterId: item.characterId, itemId: item.itemId, itemRevision: item.itemRevision, ...extra,
    }, loadedRevision, encounter.id);
  }

  async function endParked(outcome: string) {
    if (!parked) return;
    if (await session.command('endParkedSummon', {
      summonId: parked.summonId, outcome, elapsedMinutes: outcome === 'expired' ? elapsedMinutes : undefined,
    })) open = false;
  }
</script>

<button class="shell-button" type="button" disabled={busy} onclick={launch}>Evocazioni</button>
{#if open}
  <CompanionDialog title="Evocazioni" busy={session.busy} onclose={() => open = false}>
    <form class="cb-form" onsubmit={submit}>
      {#if error}<p role="alert">{error}</p>
      {:else if !sources}<p role="status">Caricamento delle fonti…</p>
      {:else if sources.items.length || sources.casts.length || sources.parked?.length}
        <label class="shell-field">Fonte
          <select bind:value={selected} onchange={resetPlacement} required>
            <option value="">Scegli una fonte</option>
            {#each sources.items as option (option.itemId)}
              <option value={option.itemId}>{option.name} · {name(option.characterId)}</option>
            {/each}
            {#each sources.casts as option (option.castId)}
              <option value={option.castId}>{option.name}{option.variantName ? ` · ${option.variantName}` : ''} · {name(option.characterId)}</option>
            {/each}
            {#each sources.parked ?? [] as option (option.summonId)}
              <option value={option.summonId}>{option.name} · Fuori incontro</option>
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
        {#if parked}
          {#if parked.remainingRounds !== null}
            <label class="shell-field">Minuti trascorsi dalla conclusione
              <input type="number" min="0" bind:value={elapsedMinutes} required />
            </label>
          {/if}
          {#if encounter}
            <label class="shell-field">Posizione <input bind:value={position} maxlength="240" required /></label>
            <label><input type="checkbox" bind:checked={unoccupied} required /> Lo spazio è libero e adatto alla creatura</label>
            {#if parked.initiative === 'independent'}
              <label class="shell-field">Totale di iniziativa
                <input type="number" bind:value={initiative} required={encounter.phase === 'running'} />
              </label>
            {/if}
            <button type="submit" class="shell-button shell-primary" disabled={busy}>Riprendi nell’incontro</button>
          {/if}
          {#if parked.canDismiss}<button type="button" class="shell-button" disabled={busy} onclick={() => endParked('dismissed')}>Attesta congedo</button>{/if}
          {#if parked.objectForm}<button type="button" class="shell-button" disabled={busy} onclick={() => endParked('dispelled')}>Attesta dissoluzione della forma</button>{/if}
          {#if parked.endsAtZero}<button type="button" class="shell-button" disabled={busy} onclick={() => endParked('zeroHitPoints')}>Attesta zero PF</button>{/if}
          {#if parked.endsOnDeath}<button type="button" class="shell-button" disabled={busy} onclick={() => endParked('dead')}>Attesta morte</button>{/if}
          {#if parked.remainingRounds !== null}
            <button type="button" class="shell-button" disabled={busy || elapsedMinutes === undefined
              || elapsedMinutes * 10 < parked.remainingRounds} onclick={() => endParked('expired')}>Attesta scadenza</button>
          {/if}
        {:else if source && encounter && item?.ready !== false}
          <label class="shell-field">Posizione <input bind:value={position} maxlength="240" required /></label>
          <label class="shell-field">Distanza in piedi <input type="number" min="0" max={source.rangeFeet} bind:value={distance} required /></label>
          <label><input type="checkbox" bind:checked={unoccupied} required /> Lo spazio è libero e adatto alla creatura</label>
          {#if item?.holding === 'unobserved'}
            <label><input type="checkbox" bind:checked={heldAtTable} required /> Il portatore impugna l’oggetto</label>
          {/if}
          {#if source.requiresVisibleSpace}
            <label><input type="checkbox" bind:checked={visibleToCaster} required /> Il lanciatore vede lo spazio scelto</label>
          {/if}
          {#if cast?.sharedResistanceTypes?.length}
            <label class="shell-field">Resistenza scelta dal lanciatore
              <select bind:value={sharedResistance} required>
                <option value="">Scegli un tipo di danno</option>
                {#each cast.sharedResistanceTypes as damageType (damageType)}
                  <option value={damageType}>{damageTypes[damageType]}</option>
                {/each}
              </select>
            </label>
          {/if}
          {#if source.initiative === 'independent'}
            <label class="shell-field">Totale di iniziativa
              <input type="number" bind:value={initiative} required={encounter.phase === 'running'} />
            </label>
          {/if}
          <button type="submit" class="shell-button shell-primary" disabled={busy}>Evoca</button>
        {:else if item?.provider === null}
          <p class="shell-hint">La creatura richiesta da questa stampa è assente dalla selezione della campagna.</p>
        {:else if item?.holding === 'released'}
          <p class="shell-hint">L’oggetto risulta rilasciato.</p>
        {:else if item}
          <p class="shell-hint">La proprietà è indisponibile. Controlla la sintonia, l’equipaggiamento e le attestazioni richieste.</p>
        {/if}
      {:else}
        <p>Nessuna evocazione da creare o riprendere.</p>
      {/if}
      <CombatCommandStatus {session} />
    </form>
  </CompanionDialog>
{/if}
