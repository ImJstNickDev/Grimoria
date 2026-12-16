<script lang="ts">
  import { optionLabel } from '../../catalog/homebrew/fields/schema';
  import { castRank, castTime, castingTerms } from './presentation';
  import type { MagicTime, SpellComponents } from './api';

  let {data}: {data: Record<string, unknown>} = $props();

  function record(value: unknown): Record<string, unknown> {
    return value !== null && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : {};
  }

  const level = $derived(typeof data.level === 'number' ? castRank(data.level) : '');
  const school = $derived(typeof data.school === 'string' ? optionLabel(data.school) : '');
  const casting = $derived([
    data.castingTime,
    ...(Array.isArray(data.castingAlternatives) ? data.castingAlternatives : []),
  ].map(time => castTime(record(time) as MagicTime)).filter(Boolean).join(' / '));
  const duration = $derived(castTime(record(data.duration) as MagicTime));
  const range = $derived.by(() => {
    const details = record(data.range);
    return typeof details.feet === 'number' ? `${details.feet} piedi`
      : typeof details.kind === 'string' ? optionLabel(details.kind) : '';
  });
  const components = $derived(castingTerms(record(data.components) as SpellComponents));
  const traits = $derived([data.ritual === true ? 'Rituale' : '', data.concentration === true ? 'Concentrazione' : ''].filter(Boolean).join(' · '));
</script>

{#if level || school || casting || duration || range || components || traits}
  <section class="spell-facts" aria-label="Proprietà dell’incantesimo">
    {#if level || school}<p>{[level, school].filter(Boolean).join(' · ')}</p>{/if}
    <dl>
      {#if casting}<div><dt>Tempo di lancio</dt><dd>{casting}</dd></div>{/if}
      {#if range}<div><dt>Portata</dt><dd>{range}</dd></div>{/if}
      {#if duration}<div><dt>Durata</dt><dd>{duration}</dd></div>{/if}
      {#if components}<div><dt>Componenti</dt><dd>{components}</dd></div>{/if}
      {#if traits}<div><dt>Proprietà</dt><dd>{traits}</dd></div>{/if}
    </dl>
  </section>
{/if}

<style>
  .spell-facts{margin-block:0 .72rem;padding:.6rem 0;border-block:1px solid var(--border);font-size:var(--label-size)}
  p{margin:0 0 .45rem;color:var(--magic);font-weight:620}
  dl{margin:0;display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:.35rem .7rem}
  dt{color:var(--muted)}
  dd{margin:0;overflow-wrap:anywhere}
</style>
