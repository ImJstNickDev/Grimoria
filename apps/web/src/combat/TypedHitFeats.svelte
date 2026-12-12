<script lang="ts">
  import { damageTypes, hpInteger } from '../game/hp-model';
  import type { DamageType } from '../game/hp-model';
  import type { HitFeatSize, TypedHitChoice, TypedHitFeat } from './model';

  type Draft = {
    hit?: boolean; critical?: boolean;
    attackerSize?: HitFeatSize; targetSize?: HitFeatSize; spaceConfirmed?: boolean;
    rerollPart?: number; rerollSides?: number; oldFace?: number; newFace?: number; subtotalWithoutDie?: number;
    extraPart?: number; extraSides?: number; extraFace?: number;
  };
  let { feats, parts, original, critical, onchange }: {
    feats: TypedHitFeat[]; parts: {type: DamageType; amount: number}[]; original: boolean; critical: boolean;
    onchange: (choices: TypedHitChoice[], complete: boolean) => void;
  } = $props();
  let drafts = $state<Record<string, Draft>>({});
  const sizes: Record<HitFeatSize, string> = {
    tiny: 'Minuscola', small: 'Piccola', medium: 'Media', large: 'Grande', huge: 'Enorme', gargantuan: 'Mastodontica',
  };
  const labels = {
    moveFiveFeet: 'Sposta di 5 piedi sul tavolo', rerollDamageDie: 'Registra il ritiro di un dado del danno',
    reduceSpeedTenFeet: 'Riduci le velocità di 10 piedi',
  };
  function key(feat: TypedHitFeat) { return JSON.stringify(feat.source); }
  function matches(feat: TypedHitFeat) {
    return parts.some(part => part.type === feat.profile.damageType && part.amount > 0);
  }
  function setChoice(feat: TypedHitFeat, field: 'hit' | 'critical', checked: boolean) {
    (drafts[key(feat)] ??= {})[field] = checked;
  }
  function die(sides: number | undefined, face: number | undefined): sides is number {
    return hpInteger(sides, 2) && sides <= 65_535 && hpInteger(face, 1) && face <= sides;
  }

  const requested = $derived.by(() => {
    const choices: TypedHitChoice[] = [];
    let complete = true;
    for (const feat of feats) {
      const draft = drafts[key(feat)];
      if (!draft?.hit && !draft?.critical) continue;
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
        if (critical && original && feat.profile.onCritical === 'extraTypedDamageDie' && draft.extraPart !== undefined
          && parts[draft.extraPart]?.type === feat.profile.damageType && die(draft.extraSides, draft.extraFace)) {
          choice.extraCriticalDie = {part: draft.extraPart, sides: draft.extraSides, face: draft.extraFace!};
        }
        complete &&= !!choice.extraCriticalDie;
      }
      if (choice.hit || choice.extraCriticalDie) choices.push(choice);
    }
    return {choices, complete};
  });
  $effect(() => onchange(requested.choices, requested.complete));
</script>

{#each feats as feat (key(feat))}
  {@const draft = drafts[key(feat)]}
  {@const hit = feat.profile.onHit}
  {#if matches(feat) || draft?.hit || draft?.critical}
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
      {#if critical && feat.profile.onCritical === 'extraTypedDamageDie'}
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
          </div>
        {/if}
      {:else if critical && matches(feat) && feat.profile.onCritical}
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
