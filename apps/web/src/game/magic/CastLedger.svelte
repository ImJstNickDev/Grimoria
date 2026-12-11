<script lang="ts">
  import type { CastRecord } from './api';
  import { castRank, castStatus } from './presentation';

  let {casts, onChoose, open = $bindable(false)}: {
    casts: CastRecord[]; onChoose: (record: CastRecord) => void; open?: boolean;
  } = $props();

  const active = $derived(casts.filter(record => record.status !== 'cancelled'));
  const drafts = $derived(active.filter(record => record.status === 'prepared').length);
  const underway = $derived(active.filter(record => record.status === 'casting' || record.status === 'delayed').length);
  const unsettled = $derived(active.filter(record => record.preview.deferredMaterial?.status === 'pending'
    && (record.status === 'confirmed' || record.status === 'resolved')).length);
</script>

{#if active.length}
  <details class="cast-ledger" bind:open>
    <summary>
      Lanci della sessione
      {#if drafts}<span>{drafts} {drafts === 1 ? 'bozza' : 'bozze'}</span>{/if}
      {#if underway}<span>{underway} in corso</span>{/if}
      {#if unsettled}<span>{unsettled} {unsettled === 1 ? 'consumo da registrare' : 'consumi da registrare'}</span>{/if}
    </summary>
    <ul class="ledger-list">
      {#each active as record (record.id)}
        <li>
          <button type="button" class="shell-button shell-plain" aria-haspopup="dialog" onclick={() => onChoose(record)}>
            <span class="ledger-spell">{record.preview.option.spellName}</span>
            <span class="ledger-meta">{record.preview.option.sourceName} · {castRank(record.preview.option.level)}</span>
            <span class="ledger-status">{castStatus(record.status)}
              {#if record.preview.deferredMaterial?.status === 'pending' && (record.status === 'confirmed' || record.status === 'resolved')}
                <small>Consumo da registrare</small>
              {/if}
            </span>
          </button>
        </li>
      {/each}
    </ul>
  </details>
{/if}

<style>
  .cast-ledger{border:1px solid var(--border);border-radius:var(--radius-control);padding:.3rem .72rem}
  summary{cursor:pointer;color:var(--accent);font-weight:620;padding:.48rem 0;min-height:var(--control-min)}
  summary span{margin-inline-start:.47rem;color:var(--muted);font-size:var(--caption-size);font-weight:400}
  .ledger-list{list-style:none;padding:0;margin:0}
  .ledger-list li{border-top:1px solid var(--border)}
  .ledger-list button{display:grid;grid-template-columns:1fr auto;width:100%;text-align:left;gap:.03rem .55rem;align-items:center;padding:.5rem .3rem}
  .ledger-spell{font:1.04rem/1.2 var(--heading);font-weight:400;color:var(--ink)}
  .ledger-meta{grid-row:2;color:var(--muted);font-size:var(--caption-size);font-weight:400}
  .ledger-status{grid-column:2;grid-row:1/3;color:var(--accent);font-size:var(--caption-size)}
  .ledger-status small{display:block;color:var(--muted)}
</style>
