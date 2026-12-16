<script lang="ts">
  import { onDestroy, untrack } from 'svelte';
  import { builderError, referenceKey, type EntryRef } from '../../builder/api';
  import { latestRequest } from '../../campaigns/view';
  import { errorStatus } from '../../campaigns/api';
  import { ApiError } from '../../ui/api';
  import Icon, { type IconName } from '../../ui/Icon.svelte';
  import { newCommandId } from '../command';
  import type { RuntimeView, RuntimeOperation } from '../runtime-api';
  import CompanionDialog from '../runtime/CompanionDialog.svelte';
  import FavoriteToggle from '../runtime/FavoriteToggle.svelte';
  import ItemDetail from './ItemDetail.svelte';
  import WalletFields from './WalletFields.svelte';
  import DepotFields from './DepotFields.svelte';
  import RewardFields from './RewardFields.svelte';
  import { maySubmitSpellbookCopy, spellbookCopyReview } from './spellbook-copy';
  import {
    coins,
    coinSummary,
    number,
    readInventory,
    submit,
    blankReward,
    rewardLabel,
    type Item,
    type Inventory,
    type Op,
    type Intent,
    type Preview,
    type Reward,
    type RewardKind,
  } from './api';
  import './inventory.css';
  let {
    campaignId,
    characterId,
    revision,
    runtime,
    onUpdate,
    onRuntime,
    restId,
  }: {
    campaignId: string;
    characterId: string;
    revision: number;
    runtime: RuntimeView | null;
    onUpdate: () => void;
    onRuntime: (op: RuntimeOperation) => Promise<void>;
    restId?: string;
  } = $props();
  type Panel = 'wallet' | 'item' | 'assign' | 'offers' | 'deposits' | 'deposit' | 'create';
  let view = $state.raw<Inventory | null>(null),
    panel = $state<Panel | null>(null),
    selected = $state(''),
    query = $state(''),
    loading = $state(false),
    busy = $state(false),
    problem = $state(''),
    error = $state(''),
    notice = $state('');
  let op = $state.raw<Op | null>(null),
    confirmed = $state.raw<{
      key: string; intent: Intent; preview: Preview; item?: Item;
      copy?: NonNullable<ReturnType<typeof spellbookCopyReview>>;
    } | null>(null),
    uncertain = $state(false);
  let reward = $state<Reward>(blankReward('grantItem')),
    recipients = $state<string[]>([]);
  const reads = latestRequest(),
    writes = latestRequest();
  let inventoryScope = '';
  const item = $derived(view?.items.find((i) => i.id === selected)),
    deposit = $derived(view?.deposits.find((i) => i.id === selected));
  const pending = $derived(view?.offers.filter((o) => o.status === 'pending') ?? []);
  const index = $derived(
    new Map(
      runtime?.eligibleFavorites
        .filter((f) => f.kind === 'weapon')
        .flatMap((f) =>
          f.itemId ? [[f.itemId, f] as const] : f.reference ? [[referenceKey(f.reference), f] as const] : [],
        ),
    ),
  );
  const favorites = $derived(new Set(runtime?.favorites.map((f) => f.id)));
  const weapons = $derived(view?.items.filter((i) => isWeapon(i) && matches(i)) ?? []),
    gear = $derived(view?.items.filter((i) => !isWeapon(i) && matches(i)) ?? []);
  const chosen = $derived(
    panel === 'assign' && recipients.length && reward.distribution
      ? { kind: 'assign', recipientIds: recipients, reward }
      : panel === 'assign'
        ? null
        : op,
  );
  const copyUnauthorized = $derived(!!confirmed?.copy &&
    !maySubmitSpellbookCopy(item, view?.isDm === true, confirmed.intent.operation));
  const copyStale = $derived(!!confirmed?.copy && !uncertain &&
    (view?.revision !== confirmed.intent.expectedRevision ||
      view?.membershipEpoch !== confirmed.intent.expectedMembershipEpoch ||
      view?.sessionId !== confirmed.intent.expectedSessionId ||
      JSON.stringify(chosen) !== confirmed.key));
  const title = $derived(
    panel === 'wallet'
      ? 'Gestione della borsa'
      : panel === 'item'
        ? item?.name
        : panel === 'assign'
          ? 'Assegna una ricompensa'
          : panel === 'offers'
            ? 'Offerte di trasferimento'
            : panel === 'deposits'
              ? 'Depositi'
              : panel === 'create'
                ? 'Prepara un deposito'
                : deposit?.name || deposit?.context,
  );
  function favoriteFor(i: Item) {
    return index.get(i.id) ?? (i.reference ? index.get(referenceKey(i.reference)) : undefined);
  }
  function isWeapon(i: Item) {
    return i.gear?.kind === 'weapon' || !!favoriteFor(i);
  }
  function matches(i: Item) {
    return !query.trim() || i.name.toLocaleLowerCase('it').includes(query.trim().toLocaleLowerCase('it'));
  }
  function glyph(i: Item): IconName {
    return isWeapon(i)
      ? 'mastery'
      : i.gear?.kind === 'armor' || i.gear?.kind === 'shield'
        ? 'armor'
        : i.gear?.requiresAttunement
          ? 'feat'
          : 'equipment';
  }
  function open(p: Panel, id = '') {
    if (busy) return;
    selected = id;
    op = null;
    confirmed = null;
    uncertain = false;
    error = '';
    panel = p;
    if (p === 'assign') {
      reward = blankReward('grantItem');
      recipients = [];
    }
  }
  function close() {
    panel = null;
    confirmed = null;
    uncertain = false;
    op = null;
    error = '';
  }
  async function load() {
    const req = reads.begin();
    loading = true;
    try {
      const data = await readInventory(campaignId, characterId, req.signal);
      if (!req.current()) return;
      view = data;
      problem = '';
      const copyOperation = confirmed?.copy ? confirmed.intent.operation
        : chosen?.kind === 'copySpellbookSpell' ? chosen : null;
      if (
        (panel === 'item' && !data.items.some((i) => i.id === selected)) ||
        (panel === 'deposit' && !data.deposits.some((d) => d.id === selected)) ||
        (copyOperation && !maySubmitSpellbookCopy(data.items.find((i) => i.id === selected), data.isDm, copyOperation))
      )
        close();
    } catch (e) {
      if (req.current()) {
        problem = builderError(e, 'L’inventario non è disponibile.');
        if ([401, 403, 404].includes(errorStatus(e) ?? 0)) {
          view = null;
          close();
        }
      }
    } finally {
      if (req.current()) loading = false;
    }
  }
  $effect(() => {
    void revision;
    const scope = `${campaignId}/${characterId}`;
    untrack(() => {
      if (scope !== inventoryScope) {
        inventoryScope = scope;
        writes.cancel();
        busy = false;
        view = null;
        close();
      }
      void load();
    });
    return () => reads.cancel();
  });
  onDestroy(() => {
    reads.cancel();
    writes.cancel();
  });
  async function review() {
    if (!view || !chosen || busy) return;
    const copying = chosen.kind === 'copySpellbookSpell';
    if (copying && !maySubmitSpellbookCopy(item, view.isDm, chosen)) return;
    const reviewedItem = item;
    const intent: Intent = {
      protocolVersion: 1,
      commandId: newCommandId(),
      expectedRevision: view.revision,
      expectedMembershipEpoch: view.membershipEpoch,
      expectedSessionId: view.sessionId,
      operation: JSON.parse(JSON.stringify(chosen)),
    };
    const req = writes.begin();
    busy = true;
    error = '';
    try {
      const response = await submit(campaignId, characterId, intent, true, req.signal);
      if (!req.current()) return;
      const preview = response.preflight ?? {};
      if (copying && !maySubmitSpellbookCopy(item, view?.isDm === true, intent.operation)) return;
      const copy = spellbookCopyReview(reviewedItem, !!view?.isDm, intent.operation, preview);
      if (copying && !copy) {
        error = 'Preventivo della trascrizione non disponibile.';
        return;
      }
      confirmed = { key: JSON.stringify(intent.operation), intent, preview, item: reviewedItem, copy: copy ?? undefined };
    } catch (e) {
      if (req.current()) {
        error = builderError(e, 'Verifica del comando non riuscita.');
        if (errorStatus(e) === 409) await load();
      }
    } finally {
      if (req.current()) busy = false;
    }
  }
  async function commit() {
    if (!confirmed || busy || copyUnauthorized || copyStale || (confirmed.copy && loading && !uncertain)) return;
    const req = writes.begin();
    busy = true;
    error = '';
    try {
      await submit(campaignId, characterId, confirmed.intent, false, req.signal);
      if (!req.current()) return;
      notice = operationLabel(confirmed.intent.operation.kind) + ' · operazione registrata.';
      close();
      await load();
      onUpdate();
    } catch (e) {
      if (!req.current()) return;
      uncertain = !(e instanceof ApiError) || e.status >= 500 || e.code === 'invalid_response';
      error = uncertain
        ? 'La risposta non è arrivata. Puoi riprovare lo stesso comando.'
        : builderError(e, 'Operazione non riuscita.');
      if (!uncertain) {
        confirmed = null;
        await load();
      }
    } finally {
      if (req.current()) busy = false;
    }
  }
  const labels: Record<string, string> = {
    walletEntry: 'Movimento della borsa',
    transferCoins: 'Trasferimento',
    convertCoins: 'Conversione',
    correctWallet: 'Correzione del saldo',
    assign: 'Assegnazione',
    offerItem: 'Offerta',
    acceptOffer: 'Accettazione',
    declineOffer: 'Rifiuto',
    cancelOffer: 'Annullamento',
    dropItem: 'Deposito dell’oggetto',
    createDeposit: 'Creazione del deposito',
    configureDeposit: 'Disponibilità del deposito',
    pickupCoins: 'Raccolta di monete',
    pickupItem: 'Raccolta',
    addDepositItem: 'Aggiunta al deposito',
    adjustDepositCoins: 'Movimento del deposito',
    removeDepositItem: 'Rimozione dal deposito',
    returnDeposit: 'Restituzione',
    revealProperty: 'Visibilità della proprietà',
    equip: 'Equipaggiamento',
    attune: 'Sintonia',
    useItem: 'Utilizzo',
    invokeItemEffect: 'Attivazione dell’effetto',
    dismissItemEffect: 'Dissoluzione dell’effetto',
    attestItemEffectDawn: 'Ripristino dell’uso all’alba',
    correctItem: 'Correzione della quantità',
    customizeItem: 'Personalizzazione',
    splitStack: 'Separazione della quantità',
    openPackage: 'Apertura del pacco',
    mergeStacks: 'Unione delle quantità',
    correctCharges: 'Correzione delle cariche',
    rechargeItem: 'Ricarica dell’esemplare',
    resolveLastCharge: 'Esito dell’ultima carica',
    studySpellbook: 'Studio del grimorio',
    copySpellbookSpell: 'Trascrizione nel grimorio',
    dropCoins: 'Deposito delle monete',
    saveDefinition: 'Salvataggio nel Compendium',
  };
  function operationLabel(kind: string) {
    return labels[kind] ?? 'Inventario';
  }
  const lastChargeLabels: Record<string, string> = {
    pending: 'Da risolvere', intact: 'Esemplare intatto', destroy: 'Esemplare distrutto',
    disableCharges: 'Proprietà a cariche esaurita', table: 'Esito attestato al tavolo',
    recoverCharges: 'Cariche recuperate',
    replaceItem: 'Esemplare trasformato',
  };
  function updateOp(value: Op | null) {
    op = value;
  }
  async function toggle(id: string) {
    try {
      await onRuntime({ kind: 'setFavorite', favoriteId: id, selected: !favorites.has(id) });
    } catch (e) {
      error = builderError(e, 'Preferito non aggiornato.');
      notice = error;
    }
  }
</script>

<section class="inv-page" aria-label="Inventario" data-inventory-revision={view?.revision}>
  <header class="inv-heading">
    <h2 class="chapter-title">Inventario</h2>
    {#if view?.isDm}<button type="button" class="shell-button" onclick={() => open('assign')}
        ><Icon name="plus" size={16} />Assegna</button
      >{/if}
  </header>
  {#if problem}<p role="alert" class="campaign-problem">
      {problem} <button type="button" class="inv-link" onclick={load}>Riprova</button>
    </p>{/if}
  {#if view}
    <div class="inv-purse">
      <h3><Icon name="currency" size={21} /> Borsa</h3>
      <dl>
        {#each coins as c}<div>
            <dt>{c.label}</dt>
            <dd>{number.format(view.wallet[c.id] ?? 0)}</dd>
          </div>{/each}
      </dl>
      {#if view.capabilities.wallet || view.capabilities.transferCoins || view.isDm}<button
          type="button"
          class="inv-link"
          onclick={() => open('wallet')}>Gestisci <Icon name="chevron-right" size={15} /></button
        >{/if}
    </div>
    <div class="inv-tools">
      <button type="button" class="inv-link" onclick={() => open('deposits')}
        ><Icon name="equipment" size={17} />Depositi{#if view.deposits.length}
          ({view.deposits.length}){/if}</button
      >
      <button type="button" class="inv-link" onclick={() => open('offers')}
        ><Icon name="list" size={17} />Offerte{#if pending.length}
          ({pending.length}){/if}</button
      >
      {#if view.items.length > 10}<input
          aria-label="Cerca nell’inventario"
          type="search"
          placeholder="Cerca un oggetto"
          bind:value={query}
        />{/if}
    </div>
    <div class="inv-columns">
      {#each [{ title: 'Armi', items: weapons }, { title: 'Equipaggiamento', items: gear }] as group}
        <section aria-label={group.title}>
          <div class="inv-bar"><h3>{group.title}</h3></div>
          <ul class="inv-list">
            {#each group.items as row (row.id)}
              {@const favorite = favoriteFor(row)}
              {@const weapon = row.gear?.weapon ?? favorite}
              <li class="inv-entry">
                <button
                  class="inv-item"
                  type="button"
                  aria-haspopup="dialog"
                  onclick={() => open('item', row.id)}
                >
                  <Icon name={glyph(row)} size={20} /><span
                    ><strong>{row.name}</strong>
                    {#if weapon?.damage.length}<small
                        >{weapon.attackBonus != null
                          ? (weapon.attackBonus >= 0 ? '+' : '') + weapon.attackBonus + ' · '
                          : ''}{weapon.damage.map((d) => d.formula + ' ' + d.damageType).join(' · ')}</small
                      >{/if}
                    {#if row.gear?.equipped || row.gear?.attuned || row.gear?.charges}<small
                        >{[
                          row.gear.equipped ? 'Equipaggiato' : '',
                          row.gear.attunementEligible === false ? 'Sintonia da verificare' : row.gear.attuned ? 'In sintonia' : '',
                          row.gear.lastChargeResolution ? 'Ultima carica da risolvere' : '',
                          row.gear.charges
                            ? 'Cariche ' +
                              (row.gear.charges.current ?? '—') +
                              ' / ' +
                              row.gear.charges.maximum
                            : '',
                        ]
                          .filter(Boolean)
                          .join(' · ')}</small
                      >{/if}</span
                  >
                  {#if row.quantity > 1}<b>×{number.format(row.quantity)}</b>{/if}<Icon
                    name="chevron-right"
                    size={15}
                  /></button
                >
                {#if favorite && runtime?.capabilities.setFavorite}<FavoriteToggle
                    name={row.name}
                    active={favorites.has(favorite.id)}
                    ontoggle={() => toggle(favorite.id)}
                  />{/if}
              </li>
            {:else}<li class="inv-empty">
                {query
                  ? 'Nessun risultato.'
                  : group.title === 'Armi'
                    ? 'Nessuna arma registrata.'
                    : 'Nessun bene registrato.'}
              </li>{/each}
          </ul>
        </section>
      {/each}
    </div>
    {#if view.attunement}<section class="inv-attune">
        <div class="inv-bar">
          <h3>Sintonia</h3>
          <span>{view.attunement.current} / {view.attunement.maximum}</span>
        </div>
        {#if view.attunement.reason}<small>{view.attunement.reason}</small>{/if}
        {#each view.items.filter((i) => i.gear?.attuned) as i}<button
            class="inv-link"
            type="button"
            onclick={() => open('item', i.id)}>{i.name}</button
          >{:else}<p class="inv-empty">Nessun oggetto in sintonia.</p>{/each}
      </section>{/if}
    {#if view.identifiedItems.length}<details class="inv-disclosure">
        <summary>Proprietà conosciute</summary>{#each view.identifiedItems as known}<h4>{known.name}</h4>
          {#each known.properties as prop}<p>{prop.label} · {prop.value}</p>{/each}{/each}
      </details>{/if}
  {:else if loading}<p class="inv-empty" role="status">Apertura dell’inventario…</p>{/if}
  <p role="status" class="inv-feedback">{notice}</p>
</section>
{#if panel && view}
  <CompanionDialog title={title ?? 'Inventario'} onclose={close} {busy}>
    <div class="inv-dialog">
      <div hidden={!!confirmed} inert={!!confirmed || busy}>
        {#if panel === 'wallet'}<WalletFields {view} {characterId} onChange={updateOp} />
        {:else if panel === 'item' && item}
          {@const fav = favoriteFor(item)}
          <ItemDetail
            {campaignId}
            {characterId}
            {view}
            {item}
            favorite={fav}
            marked={!!fav && favorites.has(fav.id)}
            onFavorite={runtime?.capabilities.setFavorite ? (f) => toggle(f.id) : undefined}
            resources={runtime?.resources}
            {restId}
            onChange={updateOp}
          />
        {:else if panel === 'assign'}
          <div class="inv-fields">
            <label
              >Ricompensa<select
                value={reward.kind}
                onchange={(e) => (reward = blankReward(e.currentTarget.value as RewardKind))}
                ><option value="grantItem">Oggetto</option><option value="grantCoins">Monete</option></select
              ></label
            >
            <RewardFields {campaignId} {reward} onChange={(r) => (reward = r)} />
            <fieldset class="inv-fields">
              <legend>Destinatari</legend><button
                type="button"
                class="inv-link"
                onclick={() =>
                  (recipients =
                    recipients.length === view!.recipients.length ? [] : view!.recipients.map((r) => r.id))}
                >{recipients.length === view.recipients.length
                  ? 'Deseleziona tutti'
                  : 'Seleziona tutti'}</button
              >
              {#each view.recipients as r}<label class="inv-check"
                  ><input type="checkbox" value={r.id} bind:group={recipients} />{r.name}</label
                >{/each}
            </fieldset>
          </div>
        {:else if panel === 'offers'}
          <ul class="inv-list">
            {#each pending as offer}<li class="inv-transaction">
                <small>{offer.direction === 'incoming' ? 'Da' : 'A'} {offer.counterpartyName}</small><strong
                  >{offer.item.name} × {offer.quantity}</strong
                >
                {#if offer.reason}<p>{offer.reason}</p>{/if}
                {#if offer.available === false}<small>Quantità non più disponibile</small>{/if}
                <div class="inv-actions">
                  {#each offer.direction === 'incoming' ? [['acceptOffer', 'Accetta'], ['declineOffer', 'Rifiuta']] : [['cancelOffer', 'Annulla offerta']] as [kind, label]}
                    <button
                      type="button"
                      class="shell-button"
                      disabled={kind === 'acceptOffer' && offer.available === false}
                      aria-pressed={op?.kind === kind && op?.offerId === offer.id}
                      onclick={() =>
                        (op = { kind, offerId: offer.id, expectedOfferRevision: offer.revision })}
                      >{label}</button
                    >{/each}
                </div>
              </li>{:else}<li class="inv-empty">Nessuna offerta in attesa.</li>{/each}
          </ul>
        {:else if panel === 'deposits'}
          <ul class="inv-picks">
            {#each view.deposits as d}<li>
                <button type="button" onclick={() => open('deposit', d.id)}
                  ><strong>{d.name || d.context}</strong><small
                    >{d.available ? 'Disponibile' : 'Nascosto'} · {d.items.length} voci</small
                  ></button
                >
              </li>{:else}<li class="inv-empty">Nessun deposito disponibile.</li>{/each}
          </ul>
          {#if view.isDm}<button type="button" class="inv-link" onclick={() => open('create')}
              ><Icon name="plus" size={16} />Prepara un deposito</button
            >{/if}
        {:else if panel === 'deposit' || panel === 'create'}<DepotFields
            {campaignId}
            {view}
            {deposit}
            onChange={updateOp}
          />{/if}
      </div>
      {#if confirmed && !copyUnauthorized}
        {@const change = confirmed.copy ? undefined : confirmed.preview.changes?.[0]?.after}
        {@const itemChange = change?._dmDetails ?? change}
        {@const lastCharge = itemChange?.lastCharge ?? itemChange?.charges?.lastCharge}
        {@const op = confirmed.intent.operation}
        {@const studyPlan = op.kind === 'studySpellbook' ? confirmed.item?.gear?.spellbookStudy?.find(
          (plan) => referenceKey(plan.class) === referenceKey(op.class as EntryRef)
        ) : undefined}
        <div class="inv-review" aria-live="polite">
          <h3>{operationLabel(confirmed.intent.operation.kind)}</h3>
          {#if confirmed.preview.before && confirmed.preview.after}
            <dl class="inv-facts">
              {#each coins.filter((c) => confirmed?.preview.before?.[c.id] !== confirmed?.preview.after?.[c.id]) as c}<div
                >
                  <dt>{c.label}</dt>
                  <dd>
                    {number.format(confirmed.preview.before[c.id] ?? 0)} → {number.format(
                      confirmed.preview.after[c.id] ?? 0,
                    )}
                  </dd>
                </div>{/each}
            </dl>
            <div class="inv-fact">
              <span>Saldo risultante</span><strong>{coinSummary(confirmed.preview.after)}</strong>
            </div>
          {/if}
          {#if confirmed.intent.operation.recipientId}<div class="inv-fact">
              <span>Destinatario</span><strong
                >{view.recipients.find((r) => r.id === confirmed?.intent.operation.recipientId)?.name}</strong
              >
            </div>{/if}
          {#if confirmed.intent.operation.coins && confirmed.intent.operation.kind !== 'correctWallet'}<div
              class="inv-fact"
            >
              <span>Importo</span><strong
                >{coinSummary(confirmed.intent.operation.coins as import('./api').Wallet)}</strong
              >
            </div>{/if}
          {#if confirmed.intent.operation.context}<div class="inv-fact">
              <span>Contesto</span><strong>{String(confirmed.intent.operation.context)}</strong>
            </div>{/if}
          {#if confirmed.intent.operation.reason}<p class="inv-review-note">
              {String(confirmed.intent.operation.reason)}
            </p>{/if}
          {#each confirmed.preview.allocations ?? [] as a}<div class="inv-fact">
              <span>{a.name || view.recipients.find((r) => r.id === a.recipientId)?.name}</span><strong
                >{rewardLabel(a.reward)}</strong
              >
            </div>{/each}
          {#if item && !confirmed.copy}<div class="inv-fact">
              <span>Oggetto</span><strong
                >{item.name}{#if confirmed.intent.operation.quantity != null}
                  × {String(confirmed.intent.operation.quantity)}{/if}</strong
              >
            </div>{/if}
          {#if confirmed.intent.operation.kind === 'openPackage'}
            {@const opening = confirmed.preview.changes?.find((change) => change.kind === 'inventory.package_opened')?.after}
            {#if opening?.quantity != null}
              <div class="inv-fact"><span>Pacchi rimanenti</span><strong>{number.format(opening.quantity)}</strong></div>
              {#each opening.components ?? [] as component}
                <div class="inv-fact"><span>{component.name}</span><strong>× {number.format(component.quantity)}</strong></div>
              {/each}
            {/if}
          {/if}
          {#if confirmed.intent.operation.kind === 'useItem' && confirmed.item}
            <div class="inv-fact">
              <span
                >{confirmed.item.gear?.charges ? 'Cariche dopo l’utilizzo' : 'Quantità dopo l’utilizzo'}</span
              ><strong
                >{(confirmed.item.gear?.charges?.current ?? confirmed.item.quantity) -
                  Number(confirmed.intent.operation.amount ?? 1)}</strong
              >
            </div>
            {#if confirmed.intent.operation.healingRoll}<div class="inv-fact">
                <span>Totale fisico di cura</span><strong
                  >{String(confirmed.intent.operation.healingRoll)}</strong
                >
              </div>{/if}
          {/if}
          {#if (confirmed.intent.operation.kind === 'rechargeItem' || lastCharge === 'recoverCharges') && itemChange?.charges}
            <div class="inv-fact"><span>Cariche dopo la ricarica</span><strong>
              {itemChange.charges.current} / {itemChange.charges.maximum}
            </strong></div>
          {/if}
          {#if studyPlan}
            <div class="inv-fact"><span>Sostituisci</span><strong>{studyPlan.removals.find(
              (spell) => referenceKey(spell.reference) === referenceKey(op.removed as EntryRef)
            )?.name}</strong></div>
            <div class="inv-fact"><span>Prepara</span><strong>{studyPlan.candidates.find(
              (spell) => referenceKey(spell.reference) === referenceKey(op.prepared as EntryRef)
            )?.name}</strong></div>
            {#if itemChange?.charges}<div class="inv-fact"><span>Cariche dopo lo studio</span><strong>
              {itemChange.charges.current} / {itemChange.charges.maximum}
            </strong></div>{/if}
          {/if}
          {#if confirmed.copy}
            <dl class="inv-facts">
              <div><dt>Incantesimo</dt><dd>{confirmed.copy.spellName}</dd></div>
              <div><dt>Grimorio di origine</dt><dd>{confirmed.copy.sourceName}</dd></div>
              <div><dt>Grimorio di destinazione</dt><dd>{confirmed.copy.destinationName}</dd></div>
              <div><dt>Tipo di trascrizione</dt><dd>{confirmed.copy.mode === 'backup' ? 'Copia di riserva' : 'Da un altro grimorio'}</dd></div>
              <div><dt>Minuti completati / richiesti</dt><dd>{number.format(confirmed.copy.completedMinutes)} / {number.format(confirmed.copy.minutes)}</dd></div>
              <div><dt>Costo verificato</dt><dd>{coinSummary(confirmed.copy.cost)}</dd></div>
              <div><dt>Pagamento</dt><dd>{confirmed.copy.payment === 'wallet' ? 'Dalla borsa' : 'Materiali già consumati al tavolo'}</dd></div>
            </dl>
            {#if copyStale}<p role="status">L’inventario è cambiato. Verifica di nuovo la trascrizione.</p>{/if}
          {/if}
          {#if lastCharge && lastChargeLabels[lastCharge]}
            <div class="inv-fact"><span>Ultima carica</span><strong>{lastChargeLabels[lastCharge]}</strong></div>
          {/if}
        </div>
      {/if}
      {#if error}<p class="campaign-problem" role="alert">{error}</p>{/if}
      {#if confirmed || chosen}<footer class="inv-footer">
          {#if confirmed}
            {#if confirmed.copy}<button type="button" class="shell-button" disabled={busy || uncertain} onclick={close}>Annulla</button>{/if}
            <button
              type="button"
              class="shell-button"
              disabled={busy || uncertain}
              onclick={() => {
                confirmed = null;
                error = '';
              }}>Modifica</button
            ><button type="button" class="shell-button shell-primary"
              disabled={busy || copyUnauthorized || copyStale || (confirmed.copy && loading && !uncertain)} onclick={commit}
              >{uncertain ? 'Riprova' : busy ? 'Registrazione…' : 'Conferma'}</button
            >
          {:else}<button
              type="button"
              class="shell-button shell-primary"
              disabled={busy || loading}
              onclick={review}>{busy ? 'Verifica…' : 'Verifica operazione'}</button
            >{/if}
        </footer>{/if}
    </div>
  </CompanionDialog>
{/if}
