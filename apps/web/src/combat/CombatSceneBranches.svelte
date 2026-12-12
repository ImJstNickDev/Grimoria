<script lang="ts">
  import { onMount } from 'svelte';
  import { combatError, readSceneBranches, type CombatSceneContext, type SceneBranchesView, type SceneDisposition } from './api';
  import type { Encounter } from './model';
  import type { CombatSession } from './session.svelte';

  let { campaignId, scene, encounter, session, catalogRevision, onclose }: {
    campaignId: string; scene: CombatSceneContext; encounter: Encounter;
    session: CombatSession; catalogRevision: number; onclose: () => void;
  } = $props();
  const headingId = $props.id();
  const branchId = headingId + '-branch';
  const dispositionId = headingId + '-disposition';
  const quantityId = headingId + '-quantity';
  const dispositions = {
    enemy: 'Ostile', ally: 'Alleata', neutral: 'Neutrale',
  } satisfies Record<SceneDisposition, string>;
  const label = (id: string) => id.charAt(0).toUpperCase() + id.slice(1).replaceAll('-', ' ');
  const key = (branch: SceneBranchesView['branches'][number]) => branch.sceneId + '/' + branch.branchId;
  let result = $state.raw<SceneBranchesView>();
  let selectedKey = $state('');
  let disposition = $state<SceneDisposition | ''>('');
  let quantityTotal = $state<number>();
  let groupTotals = $state<Record<string, number | undefined>>({});
  let error = $state('');
  let message = $state('');
  let heading = $state<HTMLHeadingElement>();
  const selected = $derived(result?.branches.find(branch => key(branch) === selectedKey));
  const selectedDisposition = $derived(selected?.disposition ?? disposition);
  const slots = $derived(selected?.kind === 'introduceCreatures' ? Object.entries(selected.slots) : []);
  const rollSlots = $derived(slots.filter(([, slot]) => slot.quantityDice));
  const quantityReady = $derived(validTotal(quantityTotal, selected?.quantityRange)
    && rollSlots.every(([id, slot]) => validTotal(groupTotals[id], slot.quantityRange)));
  const ready = $derived(Boolean(selected && selectedDisposition
    && quantityReady && result?.revision === encounter.revision && !session.busy && !session.uncertain));

  function validTotal(value: number | undefined, range: {min: number; max: number} | undefined) {
    return !range || (value !== undefined && Number.isInteger(value) && value >= range.min && value <= range.max);
  }

  function formula({count, sides, bonus}: {count: number; sides: number; bonus: number}) {
    return `${count}d${sides}${bonus > 0 ? `+${bonus}` : bonus < 0 ? bonus : ''}`;
  }

  function resetChoice() {
    disposition = '';
    quantityTotal = undefined;
    groupTotals = {};
  }

  onMount(() => heading?.focus());

  $effect(() => {
    const source = scene.source;
    const encounterId = encounter.id;
    void encounter.revision;
    void catalogRevision;
    result = undefined;
    quantityTotal = undefined;
    groupTotals = {};
    error = '';
    const request = new AbortController();
    void readSceneBranches(campaignId, source, request.signal, encounterId).then(response => {
      if (!request.signal.aborted) result = response;
    }).catch(reason => {
      if (!request.signal.aborted) error = combatError(reason, 'Rami della scena non disponibili.');
    });
    return () => request.abort();
  });

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!ready || !selected || !result) return;
    message = '';
    const done = await session.command('chooseSceneBranch', {
      source: scene.source,
      sceneId: selected.sceneId,
      branchId: selected.branchId,
      ...(selected.disposition ? {} : {disposition}),
      ...(selected.quantityDice ? {quantityTotal} : {}),
      ...(rollSlots.length ? {quantityTotals: Object.fromEntries(rollSlots.map(([id]) => [id, groupTotals[id]]))} : {}),
    }, result.revision, encounter.id);
    if (done) {
      selectedKey = '';
      resetChoice();
      message = 'Ramo confermato.';
    }
  }
</script>

<section aria-labelledby={headingId} data-pwa-update-blocked={session.busy || session.uncertain ? '' : undefined}>
  <div class="cb-section-heading">
    <h3 id={headingId} tabindex="-1" bind:this={heading}>Rami della scena · {scene.sourceName}</h3>
    <button class="shell-button shell-plain" type="button" disabled={session.busy} onclick={onclose}>Chiudi i rami</button>
  </div>
  {#if message}<p class="shell-hint" role="status">{message}</p>{/if}
  {#if error}
    <p class="shell-alert" role="alert">{error}</p>
  {:else if !result}
    <p class="shell-hint" role="status">Caricamento dei rami…</p>
  {:else if !result.branches.length}
    <p class="shell-hint" role="status">Nessun ramo disponibile per questa fonte nell’incontro.</p>
  {:else}
    <form class="cb-form" onsubmit={submit} aria-busy={session.busy}>
      <div class="shell-field">
        <label for={branchId}>Ramo</label>
        <select id={branchId} bind:value={selectedKey} onchange={resetChoice} disabled={session.busy || session.uncertain}>
          <option value="">Scegli un ramo</option>
          {#each result.branches as branch (key(branch))}
            <option value={key(branch)}>
              {label(branch.sceneId)} · {label(branch.branchId)}{(branch.quantity ?? 1) > 1 ? ` (${branch.quantity})` : ''}
            </option>
          {/each}
        </select>
      </div>
      {#if selected?.disposition}
        <p>Disposizione · {dispositions[selected.disposition]}</p>
      {:else if selected}
        <div class="shell-field">
          <label for={dispositionId}>Disposizione</label>
          <select id={dispositionId} bind:value={disposition} disabled={session.busy || session.uncertain}>
            <option value="">Scegli la disposizione</option>
            <option value="enemy">{dispositions.enemy}</option>
            <option value="ally">{dispositions.ally}</option>
            <option value="neutral">{dispositions.neutral}</option>
          </select>
        </div>
      {/if}
      {#if selected?.quantityDice}
        <div class="shell-field">
          <label for={quantityId}>Totale fisico · {formula(selected.quantityDice)}</label>
          <input id={quantityId} type="number" step="1" inputmode="numeric" min={selected.quantityRange.min}
            max={selected.quantityRange.max} bind:value={quantityTotal} disabled={session.busy || session.uncertain} required />
        </div>
      {/if}
      {#each slots as [id, slot] (id)}
        {#if slot.quantityDice}
          <div class="shell-field">
            <label for={quantityId + '-' + id}>{label(id)} · Totale fisico {formula(slot.quantityDice)}</label>
            <input id={quantityId + '-' + id} type="number" step="1" inputmode="numeric" min={slot.quantityRange.min}
              max={slot.quantityRange.max} bind:value={groupTotals[id]} disabled={session.busy || session.uncertain} required />
          </div>
        {:else}
          <p>{label(id)} · {slot.quantity}</p>
        {/if}
      {/each}
      <button type="submit" class="shell-button shell-primary" disabled={!ready}>Conferma il ramo</button>
    </form>
  {/if}
</section>
