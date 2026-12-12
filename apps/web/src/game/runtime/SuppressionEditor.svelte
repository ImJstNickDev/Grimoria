<script lang="ts">
  import type { RuntimeEffect, SetSuppression, SuppressionIntersection, SuppressionItem, SuppressionOrigin, SuppressionSource, SuppressionTarget } from '../effects-api';

  let { characterId, effect, sources, items = [], zones = [], summon = false, creature = false, busy, onapply, oncancel }: {
    characterId: string;
    effect?: RuntimeEffect;
    sources: SuppressionSource[];
    items?: SuppressionItem[];
    zones?: string[];
    summon?: boolean;
    creature?: boolean;
    busy: boolean;
    onapply: (operation: SetSuppression) => void;
    oncancel: () => void;
  } = $props();
  let sourceId = $state('');
  let subject = $state('character');
  let origin = $state<SuppressionOrigin>('ordinarySpell');
  let intersection = $state<SuppressionIntersection>('ongoing');
  const spell = $derived(effect?.reference?.entryId.startsWith('spell.'));
  const source = $derived(sources.find(candidate => candidate.id === sourceId));
  const occupying = $derived((effect?.suppressingSources ?? (subject === 'character'
    ? zones : items.find(item => item.id === subject)?.sources ?? [])).includes(sourceId));
  const ownCenter = $derived(!effect && !summon && !creature && subject === 'character' && source?.casterId === characterId);
  const protectedArea = $derived(effect?.antimagicAreaImmune && intersection === 'area' && !occupying);

  function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!source || ownCenter || protectedArea) return;
    const kind = spell === true && !origin.endsWith('Spell') ? 'ordinarySpell'
      : spell === false && !origin.endsWith('Magic') ? 'ordinaryMagic' : origin;
    const target: SuppressionTarget = effect ? {kind: 'effect', effectId: effect.id, origin: occupying ? undefined : kind, intersection}
      : summon ? {kind: 'summon'} : creature ? {kind: 'creature'} : subject === 'character' ? {kind: 'character'} : {kind: 'item', itemId: subject};
    onapply({kind: 'setSuppression', sourceId, target, enabled: !occupying});
  }
</script>

<form onsubmit={submit}>
  <h3>{effect?.name ?? (summon ? 'Posizione dell’evocazione' : creature ? 'Posizione della creatura' : 'Posizione nella zona')}</h3>
  <label class="shell-field">Fonte di soppressione
    <select required bind:value={sourceId}>
      <option value="">Seleziona una fonte</option>
      {#each sources as candidate (candidate.id)}
        <option value={candidate.id}>{candidate.title} · {candidate.casterName}</option>
      {/each}
    </select>
  </label>
  {#if !effect && items.length}
    <label class="shell-field">Bersaglio
      <select bind:value={subject}>
        <option value="character">Personaggio</option>
        {#each items as item (item.id)}
          <option value={item.id}>{item.name || 'Oggetto magico'}</option>
        {/each}
      </select>
    </label>
  {/if}
  {#if effect && !occupying}
    <label class="shell-field">Origine al tavolo
      <select bind:value={origin}>
        {#if spell !== false}
          <option value="ordinarySpell">Incantesimo</option>
          <option value="artifactOrDeitySpell">Incantesimo di un artefatto o di una divinità</option>
        {/if}
        {#if spell !== true}
          <option value="ordinaryMagic">Altro effetto magico</option>
          <option value="artifactOrDeityMagic">Altro effetto di un artefatto o di una divinità</option>
        {/if}
      </select>
    </label>
    <label class="shell-field">Intersezione
      <select bind:value={intersection}>
        <option value="ongoing">Effetto in corso sul destinatario</option>
        <option value="area">Sovrapposizione con un’area magica</option>
      </select>
    </label>
  {/if}
  {#if ownCenter}<p>Il lanciatore occupa il centro della propria zona.</p>{/if}
  {#if protectedArea}<p>L’area di questa fonte funziona anche nella zona di antimagia.</p>{/if}
  <button type="submit" class="shell-button shell-primary" disabled={busy || !source || ownCenter || protectedArea}>
    {effect ? (occupying ? 'Ripristina da questa fonte' : 'Sopprimi da questa fonte')
      : (occupying ? 'Attesta uscita' : 'Attesta ingresso')}
  </button>
  <button type="button" class="shell-button" disabled={busy} onclick={oncancel}>Annulla</button>
</form>
