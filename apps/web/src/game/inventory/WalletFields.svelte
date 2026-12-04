<script lang="ts">
  import type { Coin } from '../../builder/api';
  import { coins, coinSummary, type Inventory, type Op, type Wallet } from './api';
  let {
    view,
    characterId,
    onChange,
  }: { view: Inventory; characterId: string; onChange: (operation: Op | null) => void } = $props();
  let selected = $state(''),
    amount = $state<number | undefined>(1),
    unit = $state<Coin>('gp'),
    to = $state<Coin>('sp'),
    who = $state(''),
    reason = $state(''),
    corrected = $state<Wallet>({}),
    context = $state('');
  const modes = $derived([
    ...(view.isDm ? [['credit', 'Entrata']] : []),
    ...(view.capabilities.wallet
      ? [
          ['debit', 'Uscita'],
          ['convert', 'Converti'],
        ]
      : []),
    ...(view.capabilities.transferCoins ? [['transfer', 'Trasferisci']] : []),
    ...(view.capabilities.drop ? [['drop', 'Lascia monete']] : []),
    ...(view.isDm ? [['correct', 'Correggi']] : []),
  ]);
  const mode = $derived(selected || modes[0]?.[0] || '');
  const payment = $derived({ [unit]: amount });
  $effect(() => {
    let op: Op | null = null;
    if (mode === 'correct' && reason.trim())
      op = { kind: 'correctWallet', coins: { ...view.wallet, ...corrected }, reason };
    if (amount && Number.isSafeInteger(amount) && amount > 0) {
      if (['credit', 'debit'].includes(mode) && reason.trim())
        op = { kind: 'walletEntry', direction: mode, coins: payment, reason };
      if (mode === 'drop' && context.trim())
        op = {
          kind: 'dropCoins',
          context,
          coins: payment,
          reason: reason.trim() || 'Monete lasciate nel contesto',
        };
      if (mode === 'transfer' && who)
        op = {
          kind: 'transferCoins',
          coins: payment,
          recipientId: who,
          reason: reason.trim() || 'Trasferimento di valuta',
        };
      if (mode === 'convert' && unit !== to)
        op = {
          kind: 'convertCoins',
          from: unit,
          to,
          quantity: amount,
          reason: reason.trim() || 'Cambio di monete',
        };
    }
    onChange(op);
  });
</script>

<div class="inv-fields">
  <div class="inv-tabs" aria-label="Operazione economica">
    {#each modes as [key, title]}<button
        type="button"
        aria-pressed={mode === key}
        onclick={() => (selected = key)}>{title}</button
      >{/each}
  </div>
  {#if mode === 'correct'}
    <fieldset class="inv-fields">
      <legend>Saldo corretto</legend>{#each coins as c}<label
          >{c.label}<input
            type="number"
            min="0"
            step="1"
            value={corrected[c.id] ?? view.wallet[c.id] ?? 0}
            oninput={(e) => (corrected = { ...corrected, [c.id]: e.currentTarget.valueAsNumber })}
          /></label
        >{/each}
    </fieldset>
  {:else}
    <div class="inv-pair">
      <label>Quantità<input type="number" inputmode="numeric" min="1" step="1" bind:value={amount} /></label>
      <label
        >{mode === 'convert' ? 'Da' : 'Denominazione'}<select bind:value={unit}
          >{#each coins as c}<option value={c.id}>{c.label}</option>{/each}</select
        ></label
      >
    </div>
    {#if mode === 'convert'}<label
        >A<select bind:value={to}
          >{#each coins as c}<option value={c.id} disabled={unit === c.id}>{c.label}</option>{/each}</select
        ></label
      >{/if}
    {#if mode === 'drop'}<label>Luogo o contenitore<input bind:value={context} maxlength="160" /></label>{/if}
    {#if mode === 'transfer'}<label
        >Destinatario<select bind:value={who}
          ><option value="">Scegli un personaggio</option
          >{#each view.recipients.filter((r) => r.characterId !== characterId) as r}<option value={r.id}
              >{r.name}</option
            >{/each}</select
        ></label
      >{/if}
  {/if}
  <label
    >Motivazione<input
      maxlength="240"
      bind:value={reason}
      placeholder={mode === 'transfer'
        ? 'Trasferimento di valuta'
        : mode === 'convert'
          ? 'Cambio di monete'
          : 'Acquisto di equipaggiamento'}
    /></label
  >
  <div class="inv-fact"><span>Saldo attuale</span><strong>{coinSummary(view.wallet)}</strong></div>
  {#if view.ledger.length}
    <details class="inv-disclosure">
      <summary>Movimenti recenti</summary>
      <ul class="inv-list">
        {#each view.ledger as row (row.eventId)}<li class="inv-transaction">
            <strong>{row.reason}</strong><small>{coinSummary(row.before)} → {coinSummary(row.after)}</small>
          </li>{/each}
      </ul>
    </details>
  {/if}
</div>
