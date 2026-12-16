<script lang="ts">
  import { damageTypes, hpInteger } from '../game/hp-model';
  import type { DamageType } from '../game/hp-model';
  import type { HitFeatSize, TypedHitChoice, TypedHitFeat } from './model';

  type Draft = {
    hit?: boolean; critical?: boolean;
    attackerSize?: HitFeatSize; targetSize?: HitFeatSize; spaceConfirmed?: boolean;
    rerollPart?: number; rerollSides?: number; oldFace?: number; newFace?: number; subtotalWithoutDie?: number;
    extraPart?: number; extraSides?: number; extraFace?: number; subtotalBeforeFloor?: number;
  };
  let { feats, parts, original, critical, onchange }: {
    feats: TypedHitFeat[]; parts: {type: DamageType; amount: number}[]; original: boolean; critical: boolean;
    onchange: (choices: TypedHitChoice[], complete: boolean) => void;
  } = $props();
  let drafts = $state<Record<string, Draft>>({});
  let selectedSources = $state<Record<string, string>>({});
  const sizes: Record<HitFeatSize, string> = {
    tiny: 'Minuscola', small: 'Piccola', medium: 'Media', large: 'Grande', huge: 'Enorme', gargantuan: 'Mastodontica',
  };
  const labels = {
    moveFiveFeet: 'Sposta di 5 piedi sul tavolo', rerollDamageDie: 'Registra il ritiro di un dado del danno',
    reduceSpeedTenFeet: 'Riduci le velocità di 10 piedi',
  };
  function key(feat: TypedHitFeat) { return JSON.stringify(feat.source); }
  function matches(feat: TypedHitFeat) {
    return parts.some(part => part.type === feat.profile.damageType);
  }
  function automatic(feat: TypedHitFeat) {
    return feat.criticalAvailable && (feat.profile.onCritical === 'attacksAgainstAdvantage'
      || feat.profile.onCritical === 'targetAttackDisadvantage');
  }
  function mustSelectSource(options: TypedHitFeat[]) {
    return options.filter(automatic).length > 1;
  }
  const grouped = $derived.by(() => {
    const groups = new Map<string, TypedHitFeat[]>();
    for (const feat of feats) {
      const group = feat.profile.exclusiveGroup;
      if (!group || !matches(feat)) continue;
      const options = groups.get(group);
      if (options) options.push(feat);
      else groups.set(group, [feat]);
    }
    return groups;
  });
  function otherSourceSelected(feat: TypedHitFeat) {
    const group = feat.profile.exclusiveGroup;
    return !!group && (grouped.get(group)?.length ?? 0) > 1 && selectedSources[group] !== key(feat);
  }
  function setChoice(feat: TypedHitFeat, field: 'hit' | 'critical', checked: boolean) {
    const id = key(feat);
    if (drafts[id]) drafts[id][field] = checked;
    else drafts[id] = {[field]: checked};
  }
  function die(sides: number | undefined, face: number | undefined): sides is number {
    return hpInteger(sides, 2) && sides <= 65_535 && hpInteger(face, 1) && face <= sides;
  }

  const requested = $derived.by(() => {
    const choices: TypedHitChoice[] = [];
    let complete = [...grouped].every(([group, options]) =>
      !mustSelectSource(options) || options.some(feat => key(feat) === selectedSources[group] && automatic(feat)));
    for (const feat of feats) {
      if (otherSourceSelected(feat)) continue;
      const group = feat.profile.exclusiveGroup;
      const selectionRequired = group && mustSelectSource(grouped.get(group) ?? []);
      const draft = drafts[key(feat)];
      if (!draft?.hit && !draft?.critical) {
        if (selectionRequired && automatic(feat)) choices.push({source: feat.source});
        continue;
      }
      if (!matches(feat)) { complete = false; continue; }
      const choice: TypedHitChoice = {source: feat.source};
      if (draft.hit) {
        const selected = draft.rerollPart === undefined ? undefined : parts[draft.rerollPart];
        switch (feat.hitAvailable && feat.profile.onHit) {
          case 'moveFiveFeet':
            if (draft.attackerSize && draft.targetSize && draft.spaceConfirmed
              && Object.keys(sizes).indexOf(draft.targetSize) <= Object.keys(sizes).indexOf(draft.attackerSize) + 1) {
              choice.hit = {kind: 'moveFiveFeet', attackerSize: draft.attackerSize, targetSize: draft.targetSize,
                distanceFeet: 5, destinationUnoccupied: true};
            }
            break;
          case 'rerollDamageDie':
            if (original && draft.rerollPart !== undefined && selected
              && die(draft.rerollSides, draft.oldFace) && die(draft.rerollSides, draft.newFace)
              && (selected.amount > 0 || (hpInteger(draft.subtotalWithoutDie, -2_147_483_648)
                && draft.subtotalWithoutDie + draft.oldFace! <= 0))) {
              choice.hit = {kind: 'rerollDamageDie', part: draft.rerollPart, sides: draft.rerollSides,
                originalFace: draft.oldFace!, newFace: draft.newFace!,
                subtotalWithoutDie: selected.amount === 0 ? draft.subtotalWithoutDie : undefined};
            }
            break;
          case 'reduceSpeedTenFeet':
            choice.hit = {kind: 'reduceSpeedTenFeet'};
        }
        complete &&= !!choice.hit;
      }
      if (draft.critical) {
        const selected = draft.extraPart === undefined ? undefined : parts[draft.extraPart];
        if (critical && feat.criticalAvailable && original && feat.profile.onCritical === 'extraTypedDamageDie' && draft.extraPart !== undefined
          && selected?.type === feat.profile.damageType && die(draft.extraSides, draft.extraFace)
          && (selected.amount > 0 || (hpInteger(draft.subtotalBeforeFloor, -2_147_483_648) && draft.subtotalBeforeFloor <= 0))) {
          choice.extraCriticalDie = {part: draft.extraPart, sides: draft.extraSides, face: draft.extraFace!,
            subtotalBeforeFloor: selected.amount === 0 ? draft.subtotalBeforeFloor : undefined};
        }
        complete &&= !!choice.extraCriticalDie;
      }
      if (choice.hit || choice.extraCriticalDie || (selectionRequired && automatic(feat))) choices.push(choice);
    }
    return {choices, complete};
  });
  $effect(() => onchange(requested.choices, requested.complete));
</script>

{#each [...grouped] as [group, options] (group)}
  {#if options.length > 1}
    <label>Fonte di {options[0].name}
      <select bind:value={selectedSources[group]} required={mustSelectSource(options)}>
        <option value="">Scegli una fonte</option>
        {#each options as feat (key(feat))}
          {#if !mustSelectSource(options) || automatic(feat)}
            <option value={key(feat)}>{feat.source.packId} · {feat.source.packVersion} · rev. {feat.source.revision}</option>
          {/if}
        {/each}
      </select>
    </label>
  {/if}
{/each}

{#each feats as feat (key(feat))}
  {@const draft = drafts[key(feat)]}
  {@const hit = feat.profile.onHit}
  {#if !otherSourceSelected(feat) && (matches(feat) || draft?.hit || draft?.critical)}
    <fieldset class="hit-choices">
      <legend>{feat.name}</legend>
      {#if hit && feat.hitAvailable}
        <label><input type="checkbox" checked={!!draft?.hit}
          disabled={!draft?.hit && (!matches(feat) || (hit === 'rerollDamageDie' && !original))}
          onchange={(event) => setChoice(feat, 'hit', event.currentTarget.checked)} /> {labels[hit]}</label>
      {/if}
      {#if draft?.hit && hit === 'moveFiveFeet'}
        <div class="hit-fields">
          <label>Taglia dell’attaccante <select bind:value={draft.attackerSize}>
            <option value={undefined}>Scegli</option>
            {#each Object.entries(sizes) as [size, label] (size)}<option value={size}>{label}</option>{/each}
          </select></label>
          <label>Taglia del bersaglio <select bind:value={draft.targetSize}>
            <option value={undefined}>Scegli</option>
            {#each Object.entries(sizes) as [size, label] (size)}<option value={size}>{label}</option>{/each}
          </select></label>
        </div>
        <label><input type="checkbox" bind:checked={draft.spaceConfirmed} /> Ho spostato il bersaglio di 5 piedi in uno spazio libero</label>
      {:else if draft?.hit && hit === 'rerollDamageDie'}
        <div class="hit-fields">
          <label>Componente del danno <select bind:value={draft.rerollPart}>
            <option value={undefined}>Scegli</option>
            {#each parts as part, index (part.type)}<option value={index}>{damageTypes[part.type]}</option>{/each}
          </select></label>
          <label>Facce del dado <input type="number" min="2" step="1" bind:value={draft.rerollSides} /></label>
          <label>Faccia originale <input type="number" min="1" step="1" bind:value={draft.oldFace} /></label>
          <label>Nuova faccia <input type="number" min="1" step="1" bind:value={draft.newFace} /></label>
          {#if draft.rerollPart !== undefined && parts[draft.rerollPart]?.amount === 0}
            <label>Subtotale senza il dado <input type="number" max="0" step="1" bind:value={draft.subtotalWithoutDie} /></label>
          {/if}
        </div>
      {/if}
      {#if critical && feat.criticalAvailable && feat.profile.onCritical === 'extraTypedDamageDie'}
        <label><input type="checkbox" checked={!!draft?.critical} disabled={!draft?.critical && !original}
          onchange={(event) => setChoice(feat, 'critical', event.currentTarget.checked)} /> Registra il dado aggiuntivo del critico</label>
        {#if draft?.critical}
          <div class="hit-fields">
            <label>Componente del danno <select bind:value={draft.extraPart}>
              <option value={undefined}>Scegli</option>
              {#each parts as part, index (part.type)}
                {#if part.type === feat.profile.damageType}<option value={index}>{damageTypes[part.type]}</option>{/if}
              {/each}
            </select></label>
            <label>Facce del dado <input type="number" min="2" step="1" bind:value={draft.extraSides} /></label>
            <label>Faccia tirata <input type="number" min="1" step="1" bind:value={draft.extraFace} /></label>
            {#if draft.extraPart !== undefined && parts[draft.extraPart]?.amount === 0}
              <label>Subtotale prima della soglia zero <input type="number" max="0" step="1" bind:value={draft.subtotalBeforeFloor} /></label>
            {/if}
          </div>
        {/if}
      {:else if critical && feat.criticalAvailable && matches(feat) && feat.profile.onCritical}
        <small>{feat.profile.onCritical === 'attacksAgainstAdvantage'
          ? 'Vantaggio agli attacchi contro il bersaglio fino al turno seguente dell’attaccante.'
          : 'Svantaggio agli attacchi del bersaglio fino al turno seguente dell’attaccante.'}</small>
      {/if}
      {#if (draft?.hit || draft?.critical) && !matches(feat)}
        <small>Il danno corrente non comprende il tipo richiesto.</small>
      {/if}
    </fieldset>
  {/if}
{/each}

<style>
  .hit-choices { display: grid; gap: var(--sp-2, .5rem); margin-block: .5rem; border: 1px solid var(--border); min-inline-size: 0; }
  .hit-fields { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(10rem, 100%), 1fr)); gap: .5rem; }
  .hit-fields label { display: grid; gap: .25rem; }
  input, select { min-inline-size: 0; }
</style>
