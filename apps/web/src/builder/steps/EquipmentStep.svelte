<script lang="ts">
  import { latestRequest } from '../../campaigns/view';
  import Icon from '../../ui/Icon.svelte';
  import { builderError, catalogName, readBuilderCatalog, referenceKey } from '../api';
  import type { CatalogPage, EntryRef } from '../api';
  import { diagnosticLabel } from '../labels';
  import type { StepProps } from '../step-types';
  import { equipmentChoice } from '../draft-session';
  import EquipmentKits from './EquipmentKits.svelte';
  import EntryDetails from './EntryDetails.svelte';
  import { changePurchaseQuantity, formatCoins, formatCopper, formatPrice, nextPurchaseQuantity } from './equipment';

  let {campaignId, catalogRevision, input, evaluation, options, disabled, pending, quantityPending, onChange}: StepProps & {quantityPending?: boolean} = $props();
  type EquipItem = {entry: EntryRef; name: string; kind: string; quantity: number};

  const pageSize = 12;
  const maxQuantity = 1_000;
  const maxLines = 100;
  const requests = latestRequest();
  let query = $state('');
  let offset = $state(0);
  let retry = $state(0);
  let page = $state<CatalogPage>();
  let searchError = $state('');
  let loading = $state(true);
  let inspected = $state<string>();
  const searchCampaign = $derived(campaignId);
  const searchRevision = $derived(catalogRevision);
  const searchTerm = $derived(query.trim());

  const locked = $derived(disabled || pending);
  const quantityLocked = $derived(disabled || (pending && !quantityPending));
  const kitChoices = $derived(evaluation?.choices.filter(choice => equipmentChoice(choice, evaluation.choices)) ?? []);
  const shop = $derived(evaluation?.shop);
  const purchases = $derived(input.purchases ?? []);
  const purchaseByKey = $derived(new Map(shop?.purchases.map(row => [referenceKey(row.entry), row])));
  const catalogByKey = $derived(new Map([...options, ...(page?.entries ?? [])].map(row => [referenceKey(row.reference), row])));
  const equipped = $derived(input.equipped ?? []);
  const equippedKeys = $derived(new Set(equipped.map(referenceKey)));
  const cartIssues = $derived(evaluation?.issues.filter(issue => issue.path === '/purchases' || issue.path.startsWith('/purchases/')) ?? []);
  const equippable = $derived.by(() => {
    const items = new Map<string, EquipItem>();
    const received = shop?.sources.flatMap(source => source.items) ?? [];
    const progression = (evaluation?.grants ?? []).flatMap(({level, benefit}) =>
      (shop && level === 1) || benefit.kind !== 'entry' || !benefit.entry ? [] : [{
        entry: benefit.entry, quantity: benefit.quantity ?? 1, name: catalogName(benefit.entry, options),
      }]);
    for (const row of [...received, ...progression, ...(shop?.purchases ?? [])]) {
      const key = referenceKey(row.entry);
      const kind = catalogByKey.get(key)?.kind ?? row.entry.entryId.split('.')[0];
      if (kind !== 'armor' && kind !== 'shield') continue;
      items.set(key, {...row, kind, quantity: row.quantity + (items.get(key)?.quantity ?? 0)});
    }
    return items;
  });
  const previousEquipment = $derived(evaluation ? equipped.filter(item => !equippable.has(referenceKey(item))) : []);

  $effect(() => {
    const campaign = searchCampaign;
    const term = searchTerm;
    const start = offset;
    void searchRevision;
    void retry;
    const request = requests.begin();
    loading = true;
    page = undefined;
    inspected = undefined;
    searchError = '';
    const timer = setTimeout(async () => {
      try {
        const result = await readBuilderCatalog(campaign, {purchasable: true, query: term, limit: pageSize, offset: start}, request.signal);
        if (request.current()) page = result;
      } catch (error) {
        if (request.current()) searchError = builderError(error, 'Il catalogo degli acquisti non è disponibile.');
      } finally {
        if (request.current()) loading = false;
      }
    }, 180);
    return () => {
      clearTimeout(timer);
      if (request.current()) requests.cancel();
    };
  });

  function quantityFor(entry: EntryRef) {
    return purchases.find(row => referenceKey(row.entry) === referenceKey(entry))?.quantity ?? 0;
  }

  function changeQuantity(entry: EntryRef, quantity: number) {
    if (quantityLocked || !Number.isInteger(quantity) || quantity < 0 || quantity > maxQuantity) return;
    if (quantity > 0 && !quantityFor(entry) && purchases.length >= maxLines) return;
    onChange({...input, purchases: changePurchaseQuantity(purchases, entry, quantity)}, 'purchase-quantity');
  }

  function equip(entry: EntryRef, checked: boolean) {
    const key = referenceKey(entry);
    const kind = equippable.get(key)?.kind;
    const remaining = equipped.filter(item => {
      const itemKey = referenceKey(item);
      return itemKey !== key && (!checked || equippable.get(itemKey)?.kind !== kind);
    });
    onChange({...input, equipped: checked ? [...remaining, entry] : remaining});
  }
</script>

<div class="equipment-step">
  <section class="builder-card shop-card shop-balance">
    <h3><span class="balance-icon"><Icon name="currency" /></span>Dotazione e fondi</h3>
    {#if shop}
      <dl class="shop-totals" aria-busy={pending}>
        <div><dt>Fondi iniziali</dt><dd>{formatCopper(shop.budgetCopper)}</dd></div>
        <div><dt>Spesa</dt><dd>{formatCopper(shop.spentCopper)}</dd></div>
        <div><dt>Saldo</dt><dd class:campaign-problem={shop.remainingCopper < 0} aria-live="polite">{formatCopper(shop.remainingCopper)}</dd></div>
      </dl>
      {#if formatCoins(shop.coins)}
        <details>
          <summary>{shop.remainingCopper < 0 ? 'Monete prima degli acquisti' : 'Monete nel borsellino'}</summary>
          <p>{formatCoins(shop.coins)}</p>
        </details>
      {/if}
    {:else if evaluation}
      <p class="campaign-muted">Scegli la dotazione per vedere i fondi disponibili.</p>
    {/if}
  </section>

  <EquipmentKits choices={kitChoices} sources={shop?.sources ?? []} {input} {evaluation} {options} {disabled} {pending} {onChange} />

  <section class="builder-card shop-card">
    <h3>Acquisti</h3>
    <label class="shop-search">
      Cerca nel catalogo
      <input type="search" value={query} maxlength="256" autocomplete="off" {disabled}
        oninput={(event) => {query = event.currentTarget.value; offset = 0;}} />
    </label>
    {#if loading}
      <p class="campaign-muted" role="status">Ricerca nel catalogo…</p>
    {:else if searchError}
      <p class="campaign-problem" role="alert">{searchError}</p>
      <div class="campaign-actions"><button type="button" {disabled} onclick={() => retry++}>Riprova</button></div>
    {:else if page?.entries.length}
      <ul class="shop-rows">
        {#each page.entries as item (referenceKey(item.reference))}
          {@const quantity = quantityFor(item.reference)}
          {@const key = referenceKey(item.reference)}
          {#if item.price}
            {@const price = formatPrice(item.price)}
            {@const quantityStep = item.price.quantityStep ?? 1}
            {@const nextQuantity = nextPurchaseQuantity(quantity, quantityStep)}
            <li>
              <div class="shop-row-summary">
                <strong>{item.name}</strong>
                <span class="campaign-muted">{price.unit} · {item.sourceName}</span>
                {#if price.lot}<small class="campaign-muted">Lotto da {price.lot}</small>{/if}
                {#if price.original !== price.unit}<small class="campaign-muted">Prezzo originale: {price.original}</small>{/if}
              </div>
              <div class="shop-row-actions campaign-actions">
                <button type="button" aria-expanded={inspected === key} aria-label={`Dettagli di ${item.name}`}
                  onclick={() => inspected = inspected === key ? undefined : key}>Dettagli</button>
                <button type="button" aria-label={`Aggiungi ${item.name}`} disabled={quantityLocked || nextQuantity > maxQuantity || (!quantity && purchases.length >= maxLines)}
                  onclick={() => changeQuantity(item.reference, nextQuantity)}>Aggiungi</button>
              </div>
              {#if inspected === key}
                <div class="shop-entry"><EntryDetails {campaignId} {catalogRevision} reference={item.reference} label={`Scheda di ${item.name}`} /></div>
              {/if}
            </li>
          {/if}
        {/each}
      </ul>
    {:else}
      <p class="campaign-muted">Nessun articolo acquistabile trovato.</p>
    {/if}
    {#if !loading && (offset > 0 || page?.nextOffset != null)}
      <div class="campaign-actions shop-pages">
        <button type="button" disabled={disabled || offset === 0} onclick={() => offset = Math.max(0, offset - pageSize)}>Pagina precedente</button>
        <button type="button" disabled={disabled || page?.nextOffset == null} onclick={() => {if (page?.nextOffset != null) offset = page.nextOffset;}}>Pagina successiva</button>
      </div>
    {/if}
  </section>

  <section class="builder-card shop-card">
    <h3>Carrello</h3>
    {#each cartIssues.filter(issue => issue.path === '/purchases') as issue}
      <p class="campaign-problem" role="alert">{diagnosticLabel(issue)}</p>
    {/each}
    {#if purchases.length}
      <ul class="shop-rows" aria-busy={pending}>
        {#each purchases as purchase, index (`${index}/${referenceKey(purchase.entry)}`)}
          {@const quote = purchaseByKey.get(referenceKey(purchase.entry))}
          {@const item = catalogByKey.get(referenceKey(purchase.entry))}
          {@const name = quote?.name ?? item?.name ?? 'Articolo del Compendium'}
          {@const quantityStep = quote?.price.quantityStep ?? item?.price?.quantityStep ?? 1}
          <li class="shop-cart-row">
            <div class="shop-row-summary">
              <strong>{name}</strong>
              {#if quote}
                {@const price = formatPrice(quote.price)}
                <span class="campaign-muted">{price.unit} per unità · {formatCopper(quote.totalCopper)} in totale</span>
                {#if price.lot}<small class="campaign-muted">Lotto da {price.lot}</small>{/if}
                {#if price.original !== price.unit}<small class="campaign-muted">Prezzo originale: {price.original}</small>{/if}
              {/if}
              {#each cartIssues.filter(issue => issue.path === `/purchases/${index}` || issue.path.startsWith(`/purchases/${index}/`)) as issue}
                <span class="campaign-problem" role="alert">{diagnosticLabel(issue)}</span>
              {/each}
            </div>
            <div class="shop-cart-controls campaign-actions">
              <label class="shop-quantity">
                Quantità
                <input type="number" min={quantityStep} max={maxQuantity} step={quantityStep} value={purchase.quantity}
                  aria-label={`Quantità di ${name}`} disabled={quantityLocked}
                  onchange={(event) => {
                    const field = event.currentTarget;
                    if (field.value !== '' && field.validity.valid) changeQuantity(purchase.entry, field.valueAsNumber);
                    else field.value = String(purchase.quantity);
                  }} />
              </label>
              <button type="button" class="shop-remove" aria-label={`Rimuovi ${name}`} disabled={quantityLocked} onclick={() => changeQuantity(purchase.entry, 0)}>
                <Icon name="x" />
              </button>
            </div>
          </li>
        {/each}
      </ul>
    {:else}
      <p class="campaign-muted">Nessun acquisto selezionato.</p>
    {/if}
  </section>

  {#if equippable.size || previousEquipment.length}
    <fieldset class="builder-card shop-card shop-equipped" disabled={locked}>
      <legend>Armatura e scudo equipaggiati</legend>
      <ul class="shop-rows">
        {#each equippable as [key, item] (key)}
          <li>
            <span>{item.name}{#if item.quantity > 1} × {item.quantity}{/if}</span>
            <label class="equip-item">
              <input type="checkbox" checked={equippedKeys.has(key)} aria-label={`Equipaggia ${item.name}`}
                onchange={(event) => equip(item.entry, event.currentTarget.checked)} />
              Equipaggia
            </label>
          </li>
        {/each}
        {#each previousEquipment as item (referenceKey(item))}
          {@const name = catalogName(item, options)}
          <li>
            <span>{name} · da rimuovere</span>
            <div class="campaign-actions">
              <button type="button" aria-label={`Togli ${name} dall’equipaggiamento`} onclick={() => equip(item, false)}>Rimuovi</button>
            </div>
          </li>
        {/each}
      </ul>
    </fieldset>
  {/if}
</div>

<style>
  .equipment-step, .shop-card { display: grid; gap: .9rem; min-width: 0; }
  .shop-card h3, .shop-card p { margin: 0; overflow-wrap: anywhere; }
  .balance-icon { margin-inline-end: .4em; color: var(--gold); }
  .shop-row-summary, .shop-search { display: grid; gap: .35rem; }
  .shop-balance { position: sticky; inset-block-start: .45rem; z-index: var(--layer-sticky); background: var(--surface); }
  .shop-balance details summary { cursor: pointer; min-block-size: 2rem; }
  .shop-totals { margin: 0; display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: .5rem; }
  .shop-totals div { padding-block: .35rem; }
  .shop-totals div + div { border-inline-start: 1px solid var(--border); padding-inline-start: .5rem; }
  .shop-totals dd { margin: .25rem 0 0; font-weight: 700; font-variant-numeric: var(--numeric); overflow-wrap: anywhere; }
  .shop-rows { list-style: none; margin: 0; padding: 0; display: grid; gap: .45rem; }
  .shop-rows > li { display: flex; justify-content: space-between; align-items: center; flex-wrap: wrap; gap: .65rem; padding-block: .45rem; }
  .shop-rows > li + li { border-top: 1px solid var(--border); }
  .shop-row-actions { align-items: end; }
  .shop-entry { flex-basis: 100%; }
  .shop-cart-row .shop-row-summary { flex: 1 1 12rem; min-inline-size: 0; overflow-wrap: anywhere; }
  .shop-cart-row .shop-cart-controls { flex-wrap: nowrap; }
  .shop-quantity { display: grid; gap: .2rem; }
  .shop-quantity input { box-sizing: border-box; inline-size: 5.2rem; }
  .shop-remove {
    display: grid; place-items: center; align-self: end; box-sizing: border-box;
    inline-size: 2.75rem; min-block-size: 2.75rem; padding: 0; font-size: 1.4rem; line-height: 1;
  }
  .shop-search input { inline-size: min(100%, 28rem); }
  .shop-search input, .shop-quantity input { min-block-size: 2.75rem; padding: .45rem .65rem; border: 1px solid var(--border-strong); border-radius: .55rem; background: var(--bg); color: var(--ink); }
  .shop-equipped { margin: 0; }
  .shop-equipped legend { font-weight: 700; }
  .equip-item { display: inline-flex; gap: .45rem; min-block-size: 2.75rem; align-items: center; }
</style>
