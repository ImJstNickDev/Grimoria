<script lang="ts">
  import CompanionDialog from '../game/runtime/CompanionDialog.svelte';
  import CombatCommandStatus from './CombatCommandStatus.svelte';
  import type { CreatedObjectMaterial, Encounter } from './model';
  import type { CombatSession } from './session.svelte';

  let { encounter, session }: { encounter: Encounter; session: CombatSession } = $props();
  type Operation = 'materialize' | 'presence' | 'elapse' | 'dispel';
  const headings = {
    materialize: 'Registra l’oggetto creato', presence: 'Attesta la posizione in antimagia',
    elapse: 'Registra il tempo trascorso', dispel: 'Registra la dissoluzione',
  };
  const states = {
    available: 'Disponibile', suppressed: 'Incantesimo soppresso', absent: 'Temporaneamente assente',
    expired: 'Scaduto', dispelled: 'Dissolto',
  };
  const materials: Record<CreatedObjectMaterial, string> = {
    vegetable: 'Materia vegetale', 'stone-or-crystal': 'Pietra o cristallo', 'precious-metal': 'Metallo prezioso',
    gem: 'Gemma', 'adamantine-or-mithral': 'Adamantio o mithral',
  };

  let editing = $state<{ kind: Operation; id: string; revision: number }>();
  let name = $state('');
  let position = $state('');
  let extentFeet = $state<number>();
  let distanceFeet = $state<number>();
  let elapsedMinutes = $state<number>();
  let chosen = $state<CreatedObjectMaterial[]>([]);
  let seen = $state(false);
  let outside = $state(false);
  let sourceId = $state('');

  const casts = $derived(encounter.createdObjects?.casts ?? []);
  const objects = $derived(encounter.createdObjects?.objects ?? []);
  const cast = $derived(editing?.kind === 'materialize' ? casts.find(row => row.castId === editing?.id) : undefined);
  const object = $derived(editing?.kind !== 'materialize' ? objects.find(row => row.id === editing?.id) : undefined);
  const sources = $derived(encounter.suppressionSources ?? []);
  const source = $derived(sources.find(row => row.id === sourceId));
  const inside = $derived(Boolean(object?.suppressionSources[sourceId]));
  const busy = $derived(Boolean(session.busy || session.uncertain));
  const stale = $derived(editing !== undefined && editing.revision !== encounter.revision);
  const duration = $derived(cast && chosen.length
    ? Math.min(...cast.profile.materials.filter(row => chosen.includes(row.id)).map(row => row.durationMinutes))
    : undefined);
  const ready = $derived.by(() => {
    if (!editing || busy || stale) return false;
    if (editing.kind === 'materialize') {
      return Boolean(cast && name.trim() && position.trim() && seen && outside && duration
        && integer(extentFeet, 1, cast.cubeFeet) && integer(distanceFeet, 0, cast.rangeFeet)
        && integer(elapsedMinutes, 0, duration - 1));
    }
    if (!object || object.state === 'expired' || object.state === 'dispelled') return false;
    if (editing.kind === 'presence') return Boolean(source);
    if (editing.kind === 'elapse') return integer(elapsedMinutes, object.elapsedMinutes + 1, 4294967295);
    return true;
  });

  function integer(value: number | undefined, min: number, max: number) {
    return value !== undefined && Number.isInteger(value) && value >= min && value <= max;
  }
  function open(kind: Operation, id: string) {
    if (encounter.revision === undefined) return;
    editing = {kind, id, revision: encounter.revision};
    name = '';
    position = '';
    extentFeet = undefined;
    distanceFeet = undefined;
    elapsedMinutes = kind === 'materialize' ? 0 : undefined;
    chosen = [];
    seen = false;
    outside = false;
    sourceId = sources[0]?.id ?? '';
  }
  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!ready || !editing) return;
    const { kind, id, revision } = editing;
    const payload = kind === 'materialize'
      ? {kind,castId:id,castRevision:cast?.castRevision,name:name.trim(),position:position.trim(),extentFeet,
          distanceFeet,elapsedMinutes,materials:[...chosen],seenShapeAndMaterials:seen,outsideAntimagic:outside}
      : kind === 'presence' ? {kind,objectId:id,sourceId,inside:!inside}
      : kind === 'elapse' ? {kind,objectId:id,elapsedMinutes}
      : {kind,objectId:id};
    if (await session.command('createdObject', payload, revision, encounter.id)) editing = undefined;
  }
</script>

{#if casts.length || objects.length}
  <details class="cb-historical">
    <summary>Oggetti creati</summary>
    <ul class="cb-list">
      {#each casts as row (row.castId)}
        <li><span>{row.name}</span>
          <button type="button" class="shell-button" disabled={busy}
            onclick={() => open('materialize', row.castId)}>Registra oggetto</button></li>
      {/each}
      {#each objects as row (row.id)}
        <li>
          <strong>{row.name}</strong> · {row.position} · {states[row.state]}
          {#if row.state !== 'expired' && row.state !== 'dispelled'}
            <span> · {row.remainingMinutes} min rimanenti</span>
            <div class="cb-actions">
              {#if sources.length}
                <button type="button" class="shell-button shell-plain" disabled={busy}
                  onclick={() => open('presence', row.id)}>Attesta posizione in antimagia</button>
              {/if}
              <button type="button" class="shell-button shell-plain" disabled={busy}
                onclick={() => open('elapse', row.id)}>Registra tempo</button>
              <button type="button" class="shell-button shell-plain" disabled={busy}
                onclick={() => open('dispel', row.id)}>Registra dissoluzione</button>
            </div>
          {/if}
        </li>
      {/each}
    </ul>
  </details>
{/if}

{#if editing}
  <CompanionDialog title={headings[editing.kind]} onclose={() => { editing = undefined; }}>
    <form class="cb-form" onsubmit={submit}>
      <CombatCommandStatus {session} onresolved={() => editing = undefined} />
      {#if stale}<p class="shell-alert" role="status">Riapri l’operazione per usare lo stato aggiornato.</p>{/if}
      <fieldset class="cb-form" disabled={busy || stale}>
        {#if cast}
          <label class="shell-field">Nome<input bind:value={name} maxlength="140" required /></label>
          <label class="shell-field">Posizione<input bind:value={position} maxlength="240" required /></label>
          <label class="shell-field">Lato del cubo occupato, in piedi
            <input type="number" min="1" max={cast.cubeFeet} step="1" bind:value={extentFeet} required /></label>
          <label class="shell-field">Distanza dal lanciatore, in piedi
            <input type="number" min="0" max={cast.rangeFeet} step="1" bind:value={distanceFeet} required /></label>
          <fieldset>
            <legend>Materiali</legend>
            {#each cast.profile.materials as material (material.id)}
              <label><input type="checkbox" value={material.id} bind:group={chosen} /> {materials[material.id]}</label>
            {/each}
          </fieldset>
          {#if duration}<p class="shell-hint">Durata · {duration} min</p>{/if}
          <label class="shell-field">Minuti trascorsi dal lancio
            <input type="number" min="0" max={duration === undefined ? undefined : duration - 1}
              step="1" bind:value={elapsedMinutes} required /></label>
          <label><input type="checkbox" bind:checked={seen} /> Forma e materiali già visti dal lanciatore</label>
          <label><input type="checkbox" bind:checked={outside} /> Punto della creazione fuori dall’antimagia</label>
        {:else if object}
          <p>{object.name} · {object.position}</p>
          {#if editing.kind === 'presence'}
            <label class="shell-field">Fonte di antimagia<select bind:value={sourceId}>
              {#each sources as row (row.id)}<option value={row.id}>{row.title}</option>{/each}
            </select></label>
            <p class="shell-hint">{inside ? 'Conferma l’uscita dall’area.' : 'Conferma l’ingresso nell’area.'}</p>
          {:else if editing.kind === 'elapse'}
            <label class="shell-field">Minuti trascorsi dal lancio
              <input type="number" min={object.elapsedMinutes + 1} step="1" bind:value={elapsedMinutes} required /></label>
          {/if}
        {/if}
      </fieldset>
      <button class="shell-button shell-primary" type="submit" disabled={!ready}>Conferma</button>
    </form>
  </CompanionDialog>
{/if}
