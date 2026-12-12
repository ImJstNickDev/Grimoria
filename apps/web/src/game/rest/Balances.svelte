<script lang="ts">
  import { referenceKey } from '../../builder/api';
  import type { Changes } from './model';
  import { resourceName } from '../runtime/pages-model';
  import { reductionTargets } from '../runtime/effect-model';
  import type { RuntimeResource } from '../runtime-api';
  let {changes, resources}: {changes: Changes; resources:RuntimeResource[]} = $props();
  const rows = $derived.by(() => {
    const {before, after} = changes;
    const values: {name:string; from:string; to:string}[] = [];
    for (const balance of after.resources ?? []) {
      const was = before.resources?.find(r => r.resourceId === balance.resourceId);
      const pool = resources.find(r => r.id === balance.resourceId);
      values.push({name:pool ? resourceName(pool) : 'Risorsa', from:was ? was.current + '/' + was.maximum : '—',
        to: balance.current + '/' + balance.maximum});
    }
    if (after.hitPoints && before.hitPoints) {
      const a = before.hitPoints, b = after.hitPoints;
      values.unshift({name:'Punti Ferita',from:a.current + '/' + a.maximum,to:b.current + '/' + b.maximum});
      if (a.temporary !== b.temporary) values.push({name:'PF temporanei',from:String(a.temporary),to:String(b.temporary)});
    }
    if (before.exhaustionLevel != null && after.exhaustionLevel != null) {
      values.push({name:'Esaurimento',from:String(before.exhaustionLevel),to:String(after.exhaustionLevel)});
    }
    if (before.wildShapeToSlotUsed != null && after.wildShapeToSlotUsed != null) values.push({name:'Conversione in slot',
      from:before.wildShapeToSlotUsed ? 'Usata' : 'Disponibile', to:after.wildShapeToSlotUsed ? 'Usata' : 'Disponibile'});
    if (after.inspiration && before.inspiration) {
      const balance = (i:typeof after.inspiration) => String(Number(i.available) + Number(i.excess));
      values.push({name:'Ispirazione Eroica',from:balance(before.inspiration),to:balance(after.inspiration)});
    }
    if (after.portent) values.push({name:'Portento',from:before.portent?.join(' · ') || '—',to:after.portent.join(' · ') || '—'});
    for (const choice of after.restChoices ?? []) {
      const was = before.restChoices?.find(row => referenceKey(row.source) === referenceKey(choice.source));
      if ((was?.proficiencyCount ?? 0) !== choice.proficiencyCount) {
        values.push({name:'Competenze temporanee', from:String(was?.proficiencyCount ?? 0), to:String(choice.proficiencyCount)});
      }
    }
    for (const reduction of before.restReductions ?? []) {
      if (after.restReductions && !after.restReductions.some(row => row.effectId === reduction.effectId)) {
        values.push({name:reductionTargets[reduction.target], from:`Riduzione di ${reduction.amount}`, to:'Riduzione terminata'});
      }
    }
    if (before.usedResourceRecoveries?.length && after.usedResourceRecoveries?.length === 0) {
      values.push({name:'Capacità di recupero con azione bonus',
        from:String(before.usedResourceRecoveries.length) + ' usate', to:'Disponibili'});
    }
    return values;
  });
</script>
{#if rows.length}
  <table><thead><tr><th>Risorsa</th><th>Prima</th><th>Dopo</th></tr></thead>
  <tbody>{#each rows as row}<tr><th scope="row">{row.name}</th><td>{row.from}</td><td>{row.to}</td></tr>{/each}</tbody></table>
{:else}<p class="campaign-muted">Nessuna variazione di saldo.</p>{/if}
<style>
  table {width:100%;border-collapse:collapse;font-variant-numeric:tabular-nums}
  th,td {padding:.45rem .25rem;border-bottom:1px solid var(--border);text-align:end}
  th:first-child {text-align:start;font-weight:var(--weight-medium)}
  thead th {font:var(--caption-size) var(--sans);color:var(--muted)}
</style>
