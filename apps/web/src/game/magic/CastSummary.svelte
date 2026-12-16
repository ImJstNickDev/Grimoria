<script lang="ts">
  import { damageTypes, type DamageType } from '../hp-model';
  import type { CastPreview, CastRecord } from './api';
  import { castMode, castRank, castRoll, castStatus, castTime, magicPoints, materialTiming, reactionTriggers, resultKinds, signed, spellAbility } from './presentation';

  let {preview, record, presentation = 'full'}: {
    preview: CastPreview; record?: CastRecord; presentation?: 'full' | 'cost' | 'details' | 'ledger';
  } = $props();
  const spell = $derived(preview.option);
  const alteration = $derived(preview.metamagicEffect);
  const formula = $derived(spell.formula);
  const damageProfile = $derived(spell.damageProfile ?? []);
  const time = $derived([castTime(spell.castingTime), spell.additionalCastingMinutes ? `${spell.additionalCastingMinutes} min (rituale)` : '']
    .filter(Boolean).join(' + '));
  const duration = $derived(castTime(spell.duration));
  const targets = $derived(preview.targets.map((target, index) => {
    const allocation = record?.selection.allocations?.[index] ?? preview.allocations?.[index];
    return allocation != null ? `${target.name} × ${allocation}` : target.name;
  }).join(' · '));
  const results = $derived(record?.result?.entries?.length ? record.result.entries : record?.result ? [record.result] : []);
  const attackDice = $derived((spell.attackBonusDice ?? [])
    .map(die => `${die.sign === 'subtract' ? '−' : '+'}${die.count}d${die.sides}`).join(' '));
  const attackMode = $derived(spell.attackMode === 'advantage' ? 'Vantaggio' : spell.attackMode === 'disadvantage' ? 'Svantaggio' : '');
  const consumedParts = $derived((preview.materialBreakdown ?? []).filter(part => part.consumed));
  function damageLabel(type: string) {
    return Object.hasOwn(damageTypes,type) ? damageTypes[type as DamageType] : type;
  }


  function resourceName(amount: number) {
    return spell.mode === 'pact' || spell.mode === 'slot' ? 'slot' :
      spell.mode === 'item' ? (amount === 1 ? 'carica' : 'cariche') : (amount === 1 ? 'utilizzo' : 'utilizzi');
  }
  const costs = $derived([
    spell.cost ? `${spell.cost} ${resourceName(spell.cost)}` : '',
    ...(spell.additionalCosts ?? []).map(row => `${row.cost} · ${row.name}`),
    spell.targetUsage ? '1 uso per creatura' : '',
    preview.metamagic ? `${magicPoints(preview.metamagic.points)} di metamagia` : '',
    spell.consumeItem ? 'Consuma l’oggetto' : '',
    preview.materialCost ? `Consuma ${preview.materialCost.quantity} ${preview.materialCost.quantity === 1 ? 'componente' : 'componenti'}` : '',
    consumedParts.length ? `Consuma materiali di ${consumedParts.length} ${consumedParts.length === 1 ? 'tipo' : 'tipi'}` : '',
    preview.payment?.recorded ? 'Disponibilità del turno già registrata' :
      preview.payment?.available ? 'Disponibilità del turno' : '',
  ].filter(Boolean).join(' · '));
  const balance = $derived(spell.remaining != null && spell.cost && (!preview.metamagic || spell.mode === 'slot' || spell.mode === 'pact')
    ? Math.max(0, spell.remaining - spell.cost) : null);
</script>

{#snippet physicalResults()}
  {#if results.length}
    <div class="cast-results">
      <dt>{results.length === 1 ? 'Risultato fisico' : 'Risultati fisici'}</dt>
      <dd>
        <ul>
          {#each results as entry, index (index)}
            <li><strong>{entry.total}</strong>
              {entry.kind ? ' · ' + resultKinds[entry.kind] : ''}
              {#if entry.damageComponents?.length}
                <small> · {entry.damageComponents.map(part => `${part.total} ${damageLabel(part.type)}`).join(' + ')}</small>
              {/if}
              {#if entry.targetIndex != null && preview.targets[entry.targetIndex]} · {preview.targets[entry.targetIndex].name}{/if}
              {#if entry.reroll}<small> · Dopo il nuovo tiro, da {entry.reroll.originalTotal} a {entry.total}</small>{/if}
              {#if entry.success}<small> · Successo automatico{entry.noSaveDamage ? ', nessun danno' : ''}</small>{/if}
              {#if entry.rollMode === 'disadvantage'}<small> · {entry.linkedPhysicalSave ? 'Svantaggio' : 'Svantaggio previsto dalla fonte'}</small>
              {:else if entry.rollMode === 'advantage'}<small> · Vantaggio</small>{/if}
              {#if entry.damageSubstitution}<small> · {damageLabel(entry.damageSubstitution.from)} → {damageLabel(entry.damageSubstitution.to)}</small>{/if}
            </li>
          {/each}
        </ul>
      </dd>
    </div>
  {/if}
{/snippet}

{#snippet details()}
  <dl>
    {#if record && presentation !== 'ledger'}
      <div><dt>Stato</dt><dd>{castStatus(record.status)}</dd></div>
    {/if}
    <div><dt>Fonte</dt><dd>{spell.sourceName}</dd></div>
    {#if preview.identifiedItem?.status === 'itemFacts'}
      <div><dt>Sintonia</dt><dd>{preview.identifiedItem.requiresAttunement ? 'Richiesta' : 'Non richiesta'}</dd></div>
      {#if preview.identifiedItem.charges != null}
        <div><dt>Cariche rilevate</dt><dd>{preview.identifiedItem.charges}</dd></div>
      {/if}
    {:else if preview.identifiedItem?.status === 'tableAdjudication'}
      <div><dt>Identificazione</dt><dd>Il Dungeon Master comunica le informazioni apprese al tavolo.</dd></div>
    {/if}
    {#if preview.summonVariant}<div><dt>Variante evocata</dt><dd>{preview.summonVariant.name}</dd></div>{/if}
    <div><dt>Modalità</dt><dd>{castMode(spell.mode)}{spell.level > 0 ? ' · ' + castRank(spell.level) : ''}</dd></div>
    {#if spell.ability || spell.saveDc != null || spell.attackBonus != null}
      <div><dt>Statistiche</dt><dd>
        {[
          spell.ability ? spellAbility(spell.ability) : '',
          spell.saveDc == null ? '' : 'CD ' + spell.saveDc,
          spell.attackBonus == null ? '' : 'Attacco ' + signed(spell.attackBonus),
        ].filter(Boolean).join(' · ')}
      </dd></div>
    {/if}
    {#if attackDice || attackMode}<div><dt>Tiro per colpire</dt><dd>{[attackMode, attackDice ? attackDice + ' con dadi fisici' : ''].filter(Boolean).join(' · ')}</dd></div>{/if}
    {#if record?.reaction}
      <div><dt>Reazione</dt><dd>{reactionTriggers[record.reaction.trigger]}{#if record.reaction.resolution?.dc != null} · CD {record.reaction.resolution.dc}{/if}</dd></div>
    {/if}
    {#if targets}<div><dt>Bersagli</dt><dd>{targets}</dd></div>{/if}
    {#if time}<div><dt>Tempo di lancio</dt><dd>{time}</dd></div>{/if}
    {#if duration || spell.concentration}
      <div><dt>Durata</dt><dd>{[duration, spell.concentration ? 'Concentrazione' : ''].filter(Boolean).join(' · ')}</dd></div>
    {/if}
    {#if spell.range?.feet != null}<div><dt>Portata</dt><dd>{spell.range.feet} piedi</dd></div>{/if}
    {#if preview.metamagic}
      <div><dt>Metamagia</dt><dd>{preview.metamagic.name} · {magicPoints(preview.metamagic.points)}</dd></div>
    {/if}
    {#if alteration?.targets?.length}
      <div><dt>Bersagli della metamagia</dt><dd>{alteration.targets.flatMap(index =>
        preview.targets[index] ? [preview.targets[index].name] : []).join(' · ')}</dd></div>
    {/if}
    {#if spell.savingThrow || alteration?.save || alteration?.zeroOnSuccess}
      <div><dt>Tiro salvezza</dt><dd>{[
        spell.savingThrow ? spellAbility(spell.savingThrow.ability) : '',
        spell.savingThrow?.success === 'half' ? 'Danni dimezzati se riesce' :
          spell.savingThrow?.success === 'negates' ? 'Annulla l’esito dichiarato se riesce' :
          spell.savingThrow?.success === 'unchanged' ? 'Il tiro riguarda gli altri effetti' : '',
        alteration?.save === 'disadvantage' ? 'Svantaggio' :
          alteration?.save === 'disadvantageFirst' ? 'Svantaggio al primo tiro' :
          alteration?.save === 'automaticSuccess' ? 'Successo automatico' : '',
        alteration?.zeroOnSuccess ? 'Nessun danno in caso di successo' : '',
      ].filter(Boolean).join(' · ')}</dd></div>
    {/if}
    {#if alteration?.fromDamage && alteration.toDamage}
      <div><dt>Tipo di danno modificato</dt><dd>{damageLabel(alteration.fromDamage)} → {damageLabel(alteration.toDamage)}</dd></div>
    {/if}
    {#if alteration?.effectiveLevel != null}
      <div><dt>Livello effettivo</dt><dd>{castRank(alteration.effectiveLevel)}</dd></div>
    {/if}
    {#if preview.deferredMaterial}
      {@const deferred = preview.deferredMaterial}
      <div><dt>Consumo differito</dt><dd>{deferred.quantity} {deferred.quantity === 1 ? 'componente' : 'componenti'} {materialTiming[deferred.timing]}
        {#if deferred.status === 'settled'} · Registrato{/if}</dd></div>
    {/if}
    {#if preview.materialBreakdown?.length}
      <div class="cast-results"><dt>Componenti materiali</dt><dd>
        <ul>{#each preview.materialBreakdown as part (part.index)}
          <li>{part.description} <strong>× {part.quantity}</strong> · {part.fromInventory ? 'Inventario' : 'Al tavolo'}
            · {part.consumed ? 'A consumo' : 'Si conserva al lancio'}</li>
        {/each}</ul>
      </dd></div>
    {/if}

    {#if (presentation === 'full' || presentation === 'ledger') && (costs || preview.payment)}
      <div><dt>Costi</dt><dd>{costs || 'Disponibilità del turno da verificare'}</dd></div>
    {/if}
    {#if presentation !== 'ledger'}{@render physicalResults()}{/if}
  </dl>
{/snippet}

<section class="cast-summary" class:cost-only={presentation === 'cost'} class:details-only={presentation === 'details'}
  aria-label={presentation === 'cost' ? 'Formula e costo' : 'Riepilogo del lancio'}>
  {#if presentation === 'cost' || ((presentation === 'full' || presentation === 'ledger') && (formula || damageProfile.length))}
    <div class="cast-roll">
      {#if formula}
        <div>
          <span>{formula.kind === 'healing' ? 'Cura · dado fisico' : 'Danno · dado fisico'}</span>
          <strong>{castRoll(formula)}</strong>
        </div>
      {/if}
      {#each damageProfile as roll, index (index)}
        <div>
          <span>{roll.types.map(damageLabel).join(' / ')}</span>
          <strong>{castRoll({...roll, kind: 'damage'})}</strong>
        </div>
      {/each}
      {#if presentation === 'cost'}
        <div class="quick-cost">
          <span>Costo{balance != null ? ' e saldo' : ''}</span>
          <strong>{costs || (preview.payment ? 'Disponibilità del turno da verificare' : preview.deferredMaterial ? 'Nessun consumo immediato' : 'Nessuna risorsa consumata')}</strong>
          {#if balance != null}<small>{balance} {resourceName(balance)} dopo il lancio</small>{/if}
          {#each spell.additionalCosts ?? [] as row (row.resourceId)}
            <small>{row.name} · {Math.max(0, row.remaining - row.cost)} dopo il lancio</small>
          {/each}
          {#if preview.deferredMaterial}
            {@const deferred = preview.deferredMaterial}
            <small>{deferred.quantity} {deferred.quantity === 1 ? 'componente' : 'componenti'} {materialTiming[deferred.timing]}</small>
          {/if}
        </div>
      {/if}
    </div>
  {/if}
  {#if presentation === 'ledger' && record}
    <dl class="ledger-results">
      <div><dt>Stato</dt><dd>{castStatus(record.status)}</dd></div>
      {@render physicalResults()}
    </dl>
  {/if}
  {#if presentation === 'details' || presentation === 'ledger'}
    <details class="cast-details">
      <summary>Dettagli del lancio
        {#if spell.saveDc != null || preview.metamagic}
          <span>{[spell.saveDc == null ? '' : 'CD ' + spell.saveDc, preview.metamagic?.name ?? ''].filter(Boolean).join(' · ')}</span>
        {/if}
      </summary>
      {@render details()}
    </details>
  {:else if presentation === 'full'}
    {@render details()}
  {/if}
</section>

<style>
  .cast-summary{display:grid;gap:.55rem;border-block:1px solid var(--border);padding:.75rem 0}
  .cast-summary.cost-only,.cast-summary.details-only{border:0;padding:0}
  .cast-roll{display:flex;flex-wrap:wrap;justify-content:space-between;align-items:start;gap:.45rem .8rem;background:var(--raised);border-inline-start:2px solid var(--magic);padding:.55rem .72rem}
  .cast-roll div{display:grid;min-width:0;gap:.13rem}
  .cast-roll span,.cast-roll small{color:var(--muted);font-size:var(--caption-size)}
  .cast-roll strong{font:650 1.15rem/1.22 var(--sans);font-variant-numeric:tabular-nums;color:var(--ink)}
  .quick-cost strong{font-size:var(--label-size);overflow-wrap:anywhere}
  .cost-only .cast-roll{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(7rem,100%),1fr))}
  .cast-details{font-size:var(--label-size)}
  .cast-details summary{cursor:pointer;color:var(--accent);min-height:1.75rem}
  .cast-details summary span{color:var(--muted);margin-inline-start:.35rem}
  .cast-details dl{margin-block-start:.45rem}
  dl{margin:0;display:grid;gap:.3rem;font-size:var(--label-size)}
  dl{grid-template-columns:repeat(2,minmax(0,1fr));gap:.4rem .8rem}
  dl div{display:grid;min-width:0;gap:.04rem}
  .cast-results{grid-column:1/-1}
  .ledger-results .cast-results{grid-column:auto}
  ul{padding:0;margin:0;list-style:none}
  dt{color:var(--muted)}
  dd{margin:0;overflow-wrap:anywhere}
</style>
