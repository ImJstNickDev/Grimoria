<script lang="ts">
  import { legacyLanguageRuleLabel } from './legacy-labels';
  import type { CatalogPrice } from './api';
  import { formatPrice, moneyAmount } from './money';
  import { fieldLabel, optionLabel } from './homebrew/fields/schema';

  let { data, language, price }: { data: Record<string, unknown>; language: string; price?: CatalogPrice } = $props();

  const optionFields = new Set([
    'ability', 'category', 'endsOn', 'kind', 'mode', 'operation', 'orientation',
    'origin', 'rarity', 'savingThrows', 'shape', 'size', 'stacking', 'unit', 'visual',
  ]);
  const proseFields = new Set(['description', 'text', 'body', 'notes', 'outcome']);

  const numberFormat = new Intl.NumberFormat('it-IT');
  const unitNames: Record<string, [string, string]> = {
    action: ['azione', 'azioni'], 'bonus-action': ['azione bonus', 'azioni bonus'],
    reaction: ['reazione', 'reazioni'], round: ['round', 'round'], turn: ['turno', 'turni'],
    minute: ['minuto', 'minuti'], hour: ['ora', 'ore'], day: ['giorno', 'giorni'],
  };

  function compact(record: Record<string, unknown>, key: string): string {
    const {amount, feet, kind, mode, unit} = record;
    const count = Object.keys(record).length;
    if ((key === 'castingTime' || key === 'duration') && typeof amount === 'number' && typeof unit === 'string'
      && (count === 2 || (count === 3 && kind === 'timed'))) {
      const phrase = unitNames[unit]?.[amount === 1 ? 0 : 1] ?? unit;
      return `${numberFormat.format(amount)} ${phrase}`;
    }
    if (key === 'range' || key === 'duration') {
      if (count === 1 && typeof kind === 'string') return optionLabel(kind);
      if (count === 2 && kind === 'distance' && typeof feet === 'number') return `${numberFormat.format(feet)} piedi`;
    }
    if (key === 'movement' && count === 2 && typeof mode === 'string' && typeof feet === 'number') {
      return `${optionLabel(mode)} · ${numberFormat.format(feet)} piedi`;
    }
    return '';
  }

  function values(value: Record<string, unknown>) {
    return Object.entries(value).filter(([, item]) => item !== undefined && item !== null
      && (typeof item !== 'object' || Object.keys(item).length > 0));
  }

  function scalar(value: unknown, key: string): string {
    if (typeof value === 'boolean') return value ? 'Sì' : 'No';
    if (typeof value === 'number') return numberFormat.format(value);
    if (typeof value === 'string') return optionFields.has(key) ? optionLabel(value) : value.replace('setGaming', 'set da gioco');
    return '';
  }

  function caption(value: unknown): string {
    if (!value || typeof value !== 'object') return '';
    const row = value as Record<string, unknown>;
    if (typeof row.level === 'number') return `Livello ${row.level}`;
    return typeof row.name === 'string' ? row.name : '';
  }
</script>

{#snippet facts(record: Record<string, unknown>, nested = false)}
  <dl class="facts-list" class:nested>
    {#each values(record) as [key, value] (key)}
      {@const legacyLanguage = key === 'description' && record.kind === 'rule' && typeof value === 'string'
        ? legacyLanguageRuleLabel(value) : undefined}
      {#if nested || key !== 'cost'}
      <div class:wide={typeof value === 'object'}>
        <dt>{fieldLabel(key)}</dt>
        {#if legacyLanguage !== undefined && legacyLanguage !== value}
          <dd lang="it">{legacyLanguage}</dd>
        {:else if key === 'levels' && Array.isArray(value) && value.length > 4}
          <dd><details><summary>Mostra i livelli</summary>{@render fact(value, key)}</details></dd>
        {:else}
          <dd>{@render fact(value, key)}</dd>
        {/if}
      </div>
      {/if}
    {/each}
  </dl>
{/snippet}

{#snippet fact(value: unknown, key: string)}
  {#if Array.isArray(value)}
    {#if value.every(item => typeof item !== 'object')}
      {value.map(item => scalar(item, key)).join(', ')}
    {:else}
      <ul class="fact-items">
        {#each value as item}
          {@const label = caption(item)}
          <li>
            {#if label && item && typeof item === 'object'}
              <strong>{label}</strong>
              {#if Object.keys(item).some(field => field !== 'level' && field !== 'name')}
                {@render facts(Object.fromEntries(values(item).filter(([field]) => field !== 'level' && field !== 'name')), true)}
              {/if}
            {:else}
              {@render fact(item, key)}
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
  {:else if value !== null && typeof value === 'object'}
    {@const record = value as Record<string, unknown>}
    {@const summary = compact(record, key)}
    {#if summary}
      {summary}
    {:else if typeof record.target === 'string' && Object.keys(record).length === 1}
      <code>{record.target}</code>
    {:else if values(record).length}
      {@render facts(record, true)}
    {/if}
  {:else}
    {@const prose = typeof value === 'string' && proseFields.has(key)}
    <span class:reading-prose={prose} lang={prose ? language : undefined}>{scalar(value, key)}</span>
  {/if}
{/snippet}

<section class="catalog-stack entry-facts" aria-label="Dati della voce">
  <h4>Dati della voce</h4>
  {#if price}
    <dl class="facts-list price-facts">
      <div>
        <dt>{fieldLabel('cost')}</dt>
        <dd>
          {#if 'currency' in price}
            {@const quote = formatPrice(price)}
            <strong>{quote.unit}</strong>
            {#if quote.lot}<span>Lotto da {quote.lot}</span>{/if}
            {#if quote.original !== quote.unit}<small>Prezzo originale: {quote.original}</small>{/if}
          {:else}
            <strong>{moneyAmount(price.amount)} {price.symbol ?? price.name}</strong>
            {#if price.symbol}<small>{price.name}</small>{/if}
          {/if}
        </dd>
      </div>
    </dl>
  {/if}
  {@render facts(data)}
</section>

<style>
  .entry-facts {
    border-block-start: 1px solid var(--border);
    padding-block-start: .8rem;
  }

  .facts-list {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 9rem), 1fr));
    gap: .55rem 1rem;
    min-width: 0;
  }

  .price-facts dd { display: grid; gap: .15rem; }
  .price-facts small { color: var(--muted); }

  .facts-list > .wide {
    grid-column: 1 / -1;
  }

  .facts-list > div {
    min-width: 0;
  }

  .facts-list dt {
    color: var(--muted);
    font-size: .82rem;
    line-height: 1.4;
  }

  .facts-list dd {
    margin: .15rem 0 0;
  }

  .facts-list.nested {
    padding-inline-start: .7rem;
    border-inline-start: 1px solid var(--border);
  }

  .fact-items {
    list-style: none;
    padding: 0;
  }

  .fact-items > li {
    padding-block: .4rem;
  }

  .fact-items > li + li {
    border-block-start: 1px solid var(--border);
  }

  .fact-items strong {
    display: block;
    margin-block-end: .25rem;
  }
</style>
