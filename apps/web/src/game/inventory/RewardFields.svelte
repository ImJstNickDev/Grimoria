<script lang="ts">
  import { builderError, type Coin } from '../../builder/api';
  import { coins, readInventory, type Item, type Reward, type Wallet } from './api';
  import ItemFields from './ItemFields.svelte';
  import './inventory.css';
  let {
    campaignId,
    reward,
    onChange,
    characters = [],
  }: {
    campaignId: string;
    reward: Reward;
    onChange: (value: Reward) => void;
    characters?: { id: string; name: string }[];
  } = $props();
  let selectedCharacter = $state(''),
    items = $state.raw<Item[]>([]),
    error = $state(''),
    editingCoin = $state<Coin>('gp');
  const unit = $derived((Object.keys(reward.coins ?? {})[0] as Coin | undefined) ?? editingCoin);
  const target = $derived(items.find((i) => i.id === reward.itemId));
  $effect(() => {
    const campaign = campaignId,
      who = selectedCharacter;
    items = [];
    error = '';
    if (reward.kind !== 'revealProperty' || !who) return;
    const ctl = new AbortController();
    readInventory(campaign, who, ctl.signal)
      .then((result) => {
        if (!ctl.signal.aborted) items = result.items.filter((i) => i.properties.some((p) => p.id));
      })
      .catch((e) => {
        if (!ctl.signal.aborted) error = builderError(e, 'Inventario non disponibile.');
      });
    return () => ctl.abort();
  });
  function money(coins: Wallet) {
    onChange({ ...reward, coins });
  }
</script>

<div class="inv-fields">
  {#if reward.kind === 'grantItem'}
    <ItemFields {campaignId} item={reward.item ?? {}} onChange={(item) => onChange({ ...reward, item })} />
    <label
      >Quantità<input
        type="number"
        inputmode="numeric"
        min="1"
        step="1"
        value={reward.quantity}
        oninput={(e) => onChange({ ...reward, quantity: e.currentTarget.valueAsNumber || undefined })}
      /></label
    >
  {:else if reward.kind === 'grantCoins'}
    <div class="inv-pair">
      <label
        >Quantità<input
          type="number"
          inputmode="numeric"
          min="1"
          step="1"
          value={reward.coins?.[unit]}
          oninput={(e) => money({ [unit]: e.currentTarget.valueAsNumber || 0 })}
        /></label
      >
      <label
        >Denominazione<select
          value={unit}
          onchange={(e) => {
            editingCoin = e.currentTarget.value as Coin;
            money({ [editingCoin]: reward.coins?.[unit] ?? 1 });
          }}
          >{#each coins as coin}<option value={coin.id}>{coin.label}</option>{/each}</select
        ></label
      >
    </div>
  {:else}
    <label
      >Inventario<select
        value={selectedCharacter}
        onchange={(e) => {
          selectedCharacter = e.currentTarget.value;
        }}
        ><option value="">Scegli un personaggio</option>{#each characters as who}<option value={who.id}
            >{who.name}</option
          >{/each}</select
      ></label
    >
    {#if selectedCharacter}
      <label
        >Oggetto<select
          value={reward.itemId ?? ''}
          onchange={(e) => onChange({ ...reward, itemId: e.currentTarget.value, propertyId: undefined })}
          ><option value="">Scegli un oggetto</option>{#each items as item}<option value={item.id}
              >{item.name}</option
            >{/each}</select
        ></label
      >
      {#if target}<label
          >Proprietà da rivelare<select
            value={reward.propertyId ?? ''}
            onchange={(e) => onChange({ ...reward, propertyId: e.currentTarget.value })}
            ><option value="">Scegli una proprietà</option
            >{#each target.properties.filter((p) => p.id) as p}<option value={p.id}>{p.label}</option
              >{/each}</select
          ></label
        >{/if}
    {:else if reward.propertyId}<small>La proprietà selezionata è collegata all’esperienza.</small>{/if}
    {#if error}<p role="alert">{error}</p>{/if}
  {/if}
  {#if reward.kind !== 'revealProperty'}
    <label
      >Distribuzione<select
        value={reward.distribution ?? ''}
        onchange={(e) => onChange({ ...reward, distribution: e.currentTarget.value as 'each' | 'total' })}
        ><option value="" disabled>Scegli come distribuire</option><option value="each"
          >A ciascun personaggio</option
        ><option value="total">Un totale da dividere</option></select
      ></label
    >
    <label
      >Motivazione<input
        maxlength="240"
        value={reward.reason ?? ''}
        oninput={(e) => onChange({ ...reward, reason: e.currentTarget.value })}
      /></label
    >
  {/if}
</div>
