<script lang="ts">
  import type { Coin } from '../../builder/api';
  import { coins, coinSummary, type Deposit, type Inventory, type ItemInput, type Op } from './api';
  import ItemFields from './ItemFields.svelte';
  let {
    campaignId,
    view,
    deposit,
    onChange,
  }: { campaignId: string; view: Inventory; deposit?: Deposit; onChange: (op: Op | null) => void } = $props();
  let action = $state(''),
    selected = $state(''),
    quantity = $state<number | undefined>(1),
    unit = $state<Coin>('gp'),
    stock = $state<ItemInput>({});
  let name = $state(''),
    desc = $state(''),
    context = $state(''),
    audience = $state('hidden'),
    available = $state(false),
    recipients = $state<string[]>([]);
  function configure() {
    if (!deposit) return;
    name = deposit.name ?? deposit.context;
    desc = deposit.description ?? '';
    context = deposit.context;
    available = deposit.available;
    audience = deposit.audience ?? 'hidden';
    recipients = [...(deposit.recipientIds ?? [])];
    action = 'configure';
  }
  $effect(() => {
    const base = deposit ? { depositId: deposit.id, expectedDepositRevision: deposit.revision } : {};
    let op: Op | null = null;
    const item = deposit?.items.find((i) => i.id === selected);
    if (!deposit && name.trim() && context.trim())
      op = { kind: 'createDeposit', name, description: desc, context };
    if (deposit && action === 'configure' && name.trim())
      op = {
        kind: 'configureDeposit',
        ...base,
        name,
        description: desc,
        context,
        available,
        audience,
        recipientIds: audience === 'selected' ? recipients : [],
      };
    if (item && action === 'pickup' && quantity && quantity <= item.quantity)
      op = { kind: 'pickupItem', ...base, itemId: item.id, expectedItemRevision: item.revision, quantity };
    if (deposit && action === 'pickupCoins' && quantity && quantity > 0)
      op = { kind: 'pickupCoins', ...base, coins: { [unit]: quantity } };
    if (deposit && action === 'stock' && (stock.name?.trim() || stock.reference) && quantity && quantity > 0)
      op = { kind: 'addDepositItem', ...base, item: stock, quantity };
    if (deposit && ['credit', 'debit'].includes(action) && quantity && quantity > 0)
      op = {
        kind: 'adjustDepositCoins',
        ...base,
        direction: action,
        coins: { [unit]: quantity },
        reason: 'Gestione del deposito',
      };
    if (deposit && item && action === 'remove' && quantity && quantity <= item.quantity)
      op = {
        kind: 'removeDepositItem',
        ...base,
        itemId: item.id,
        expectedItemRevision: item.revision,
        quantity,
        reason: 'Correzione del deposito',
      };
    if (deposit && action === 'return') op = { kind: 'returnDeposit', ...base };
    onChange(op);
  });
</script>

<div class="inv-fields">
  {#if deposit}
    {#if deposit.description}<p class="inv-description">{deposit.description}</p>{/if}
    <ul class="inv-list">
      {#each deposit.items as item}<li>
          <div class="inv-depot-row">
            <span><strong>{item.name}</strong><small>Quantità {item.quantity}</small></span>
            {#if view.capabilities.pickup && deposit.available}<button
                type="button"
                class="inv-link"
                onclick={() => {
                  selected = item.id;
                  quantity = 1;
                  action = 'pickup';
                }}>Raccogli</button
              >{/if}
            {#if view.isDm}<button
                type="button"
                class="inv-link"
                onclick={() => {
                  selected = item.id;
                  quantity = 1;
                  action = 'remove';
                }}>Rimuovi</button
              >{/if}
          </div>
        </li>{:else}<li class="inv-empty">Nessun oggetto nel deposito.</li>{/each}
    </ul>
    {#if deposit.coins && Object.values(deposit.coins).some(Boolean)}<div class="inv-fact">
        <span>{coinSummary(deposit.coins)}</span>{#if deposit.available && view.capabilities.pickup}<button
            type="button"
            class="inv-link"
            onclick={() => {
              action = 'pickupCoins';
              quantity = 1;
            }}>Raccogli monete</button
          >{/if}
      </div>{/if}
    {#if view.isDm}<div class="inv-actions">
        <button type="button" class="shell-button" onclick={configure}>Disponibilità e pubblico</button>
        <button type="button" class="shell-button" onclick={() => (action = 'stock')}>Aggiungi oggetto</button
        >
        <button type="button" class="shell-button" onclick={() => (action = 'credit')}>Aggiungi monete</button
        >
        <button type="button" class="shell-button" onclick={() => (action = 'debit')}>Rimuovi monete</button>
        {#if deposit.canReturn}<button type="button" class="shell-button" onclick={() => (action = 'return')}
            >Restituisci all’origine</button
          >{/if}
      </div>{/if}
  {/if}
  {#if !deposit || action === 'configure'}
    <label
      >Nome del deposito<input maxlength="160" bind:value={name} placeholder="Cassa del santuario" /></label
    >
    <label>Contesto<input maxlength="160" bind:value={context} placeholder="Cripta orientale" /></label>
    <label>Descrizione visibile<textarea rows="2" bind:value={desc} maxlength="2000"></textarea></label>
    {#if deposit}
      <label
        >Pubblico<select bind:value={audience}
          ><option value="hidden">Solo Dungeon Master</option><option value="selected"
            >Personaggi scelti</option
          ><option value="campaign">Gruppo della campagna</option></select
        ></label
      >
      {#if audience === 'selected'}<fieldset class="inv-fields">
          <legend>Destinatari</legend>{#each view.recipients as r}<label class="inv-check"
              ><input type="checkbox" value={r.id} bind:group={recipients} />{r.name}</label
            >{/each}
        </fieldset>{/if}
      <label class="inv-check"
        ><input type="checkbox" bind:checked={available} />Rendi disponibile per la raccolta</label
      >
    {:else}<p class="inv-notice">
        Il deposito nasce nascosto. Potrai preparare il contenuto prima di scegliere il pubblico.
      </p>{/if}
  {/if}
  {#if action === 'stock'}<ItemFields {campaignId} item={stock} onChange={(v) => (stock = v)} />{/if}
  {#if ['pickup', 'remove', 'stock', 'pickupCoins', 'credit', 'debit'].includes(action)}
    {#if ['pickup', 'remove'].includes(action)}<strong
        >{deposit?.items.find((i) => i.id === selected)?.name}</strong
      >{/if}
    <label>Quantità<input type="number" step="1" min="1" inputmode="numeric" bind:value={quantity} /></label>
    {#if ['credit', 'debit', 'pickupCoins'].includes(action)}<label
        >Denominazione<select bind:value={unit}
          >{#each coins as c}<option value={c.id}>{c.label}</option>{/each}</select
        ></label
      >{/if}
  {/if}
</div>
