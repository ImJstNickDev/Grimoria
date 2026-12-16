<script lang="ts">
  import type { CreatedObjectCollection } from '../../combat/model';
  import type { CreatedMaterialSelection } from './api';

  let {objects, parts, selected, onchange}: {
    objects: CreatedObjectCollection['objects']; parts?: {description: string}[];
    selected?: CreatedMaterialSelection; onchange: (value?: CreatedMaterialSelection) => void;
  } = $props();
  const row = $derived(objects.find(object => object.id === selected?.objectId));
  const outdated = $derived(selected && row?.revision !== selected.objectRevision);
  function choose(id: string) {
    const object = objects.find(candidate => candidate.id === id);
    onchange(object?.revision === undefined ? undefined
      : {objectId: id, objectRevision: object.revision, partIndex: parts?.length === 1 ? 0 : undefined, attested: false});
  }
</script>

{#if objects.length || selected}
  <fieldset class="created-material">
    <legend>Origine Creazione al tavolo</legend>
    <label>Oggetto creato
      <select value={selected?.objectId ?? ''} onchange={event => choose(event.currentTarget.value)}>
        <option value="">Nessun oggetto creato selezionato</option>
        {#if selected && !row}<option value={selected.objectId} disabled>Oggetto indisponibile</option>{/if}
        {#each objects as candidate (candidate.id)}
          <option value={candidate.id}>{candidate.name} · {candidate.position}</option>
        {/each}
      </select>
    </label>
    {#if selected}
      {#if outdated}
        <p role="status">La disponibilità dell’oggetto è cambiata. Selezionalo di nuovo.</p>
        {#if row}<button type="button" class="shell-button shell-plain" onclick={() => choose(row.id)}>Aggiorna selezione</button>{/if}
      {:else}
        {#if parts?.length}
          <label>Componente usata
            <select value={selected.partIndex ?? ''} onchange={event => {
              if (!selected) return;
              onchange({...selected, partIndex: event.currentTarget.value === '' ? undefined : Number(event.currentTarget.value), attested: false});
            }}>
              <option value="">Scegli una componente</option>
              {#each parts as part, index (index)}<option value={index}>{part.description}</option>{/each}
            </select>
          </label>
        {/if}
        <label class="attest"><input type="checkbox" checked={selected.attested}
          onchange={event => { if (selected) onchange({...selected, attested:event.currentTarget.checked}); }} />
          Attesto che questo oggetto è stato usato come componente con la quantità e il valore richiesti.</label>
        <p>Registrare il tentativo fa fallire l’incantesimo e addebita il costo del lancio.</p>
      {/if}
    {/if}
  </fieldset>
{/if}

<style>
  .created-material { display: grid; min-inline-size: 0; gap: .4rem; border: 1px solid var(--border); border-radius: var(--radius-control); }
  label { display: grid; gap: .2rem; }
  label.attest { display: flex; align-items: flex-start; }
  p { margin: 0; color: var(--muted); font-size: var(--caption-size); }
</style>
