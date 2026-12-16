<script lang="ts">
  import { readEntry, authorizedIllustrationUrl, type CatalogDetail } from '../../catalog/api';
  import { builderError, referenceKey } from '../../builder/api';
  import { resourceName } from '../runtime/pages-model';
  import type { RuntimeFavorite, RuntimeResource } from '../runtime-api';
  import EntryFacts from '../../catalog/EntryFacts.svelte';
  import Icon from '../../ui/Icon.svelte';
  import { coinSummary, coins, number, type Item, type Inventory, type Op, type SpellbookCopyPayment } from './api';
  import { spellbookCopyKey, spellbookCopyOperation, spellbookCopyOptions } from './spellbook-copy';

  let {
    campaignId,
    characterId,
    item,
    view,
    onChange,
    favorite,
    marked = false,
    onFavorite,
    resources = [],
    restId,
  }: {
    campaignId: string;
    characterId: string;
    item: Item;
    view: Inventory;
    onChange: (op: Op | null) => void;
    favorite?: RuntimeFavorite;
    marked?: boolean;
    onFavorite?: (favorite: RuntimeFavorite) => void;
    resources?: RuntimeResource[];
    restId?: string;
  } = $props();
  let action = $state(''),
    quantity = $state<number | undefined>(1),
    result = $state<number | undefined>(),
    recovered = $state<number | undefined>(),
    occurrence = $state<number | undefined>(),
    who = $state(''),
    context = $state(''),
    reason = $state(''),
    attest = $state(false),
    property = $state(''),
    grant = $state(true),
    resource = $state('');
  let detail = $state.raw<CatalogDetail | null>(null),
    error = $state(''),
    expand = $state(false);
  const gear = $derived(item.gear),
    caps = $derived(view.capabilities);
  const recharge = $derived(gear?.rechargeEvent);
  const lastCharge = $derived(gear?.lastChargeResolution);
  const timedEffect = $derived(gear?.timedItemEffect);
  const timedAction = $derived(timedEffect?.timing === 'bonusAction' ? 'azione bonus' : 'azione');
  const timedPresence = { touch: 'toccare', held: 'impugnare', worn: 'indossare' };
  const lastRecovery = $derived(lastCharge?.recovery?.trigger === result ? lastCharge?.recovery : undefined);
  let studyClass = $state(''), studyRemoved = $state(''), studyPrepared = $state('');
  const study = $derived(gear?.spellbookStudy?.find((plan) => referenceKey(plan.class) === studyClass) ?? gear?.spellbookStudy?.[0]);
  let copyKey = $state(''), copyMinutes = $state<number | undefined>(),
    copyPayment = $state<'' | SpellbookCopyPayment['kind']>('');
  const copyOptions = $derived(spellbookCopyOptions(item));
  const copy = $derived(copyOptions.find((option) => spellbookCopyKey(option) === copyKey));
  function chooseCopy(key: string) {
    copyKey = key;
    copyMinutes = undefined;
    copyPayment = '';
    reason = '';
    attest = false;
  }
  const requiresTableOutcome = $derived(lastCharge?.table && (!lastCharge.sides || result === lastCharge.tableRollTrigger));
  let mergeId = $state(''),
    name = $state(''),
    description = $state(''),
    maximum = $state<number | undefined>(),
    exception = $state(false);
  const transfers = $derived(view.recipients.filter((r) => r.characterId !== characterId));
  const sources = $derived(view.items.filter((i) => i.id !== item.id && i.name === item.name));
  const weapon = $derived(gear?.weapon);
  let technique = $state(0);
  const option = $derived(weapon?.options?.[technique]);
  function styleLabel(o: import('./api').WeaponOption) {
    const mode = o.attackMode === 'thrown' ? 'Lancio' : o.attackMode === 'ranged' ? 'A distanza' : 'Mischia';
    return [mode, o.ability === 'dex' ? 'Destrezza' : 'Forza', o.grip === 'twoHands' ? 'Due mani' : '']
      .filter(Boolean)
      .join(' · ');
  }
  const attack = $derived(option?.attackBonus ?? weapon?.attackBonus ?? favorite?.attackBonus);
  const damage = $derived(option?.damage ?? weapon?.damage ?? favorite?.damage ?? []);
  const rechargeNames: Record<string, string> = {
    'short-rest': 'Riposo breve',
    'long-rest': 'Riposo lungo',
    dawn: 'Alba',
    daily: 'Giornaliero',
    manual: 'Al tavolo',
    none: 'Nessun recupero',
  };
  const administrative = new Set(['save', 'custom', 'charges', 'correct', 'identify', 'recharge', 'attestItemCurse', 'timedDawn']);
  const choices = $derived([
    ...(caps.equip && (gear?.canEquip || gear?.equipped) ? [['equip', gear.equipped ? 'Disequipaggia' : 'Equipaggia']] : []),
    ...(caps.equip && weapon?.allocation?.armor != null && weapon.allocation.trigger === 'firstAttackOnOwnTurn'
      ? [['holdAllocation', weapon.allocation.held ? 'Lascia l’impugnatura' : 'Attesta l’impugnatura']] : []),
    ...(caps.use && gear?.canUse ? [['use', 'Utilizza']] : []),
    ...(caps.use && item.fixedPackage ? [['openPackage', 'Apri il pacco']] : []),
    ...(caps.use && timedEffect?.available ? [['invokeTimed', 'Attiva l’effetto']] : []),
    ...(caps.use && timedEffect?.canDismiss ? [['dismissTimed', 'Dissolvi l’effetto']] : []),
    ...(view.isDm && caps.use && timedEffect?.pendingDawn ? [['timedDawn', 'Attesta l’alba']] : []),
    ...(caps.use && study ? [['study', 'Studia il grimorio']] : []),
    ...(copyOptions.length ? [['copySpellbook', 'Copia un incantesimo']] : []),
    ...(caps.use && lastCharge && (!lastCharge.table || view.isDm) ? [['lastCharge', 'Risolvi l’ultima carica']] : []),
    ...(caps.attune && (gear?.attuned || (gear?.requiresAttunement && (gear?.attunementEligible !== false || view.isDm)))
      ? [['attune', gear.attuned ? 'Interrompi sintonia' : 'Sintonizza']]
      : []),
    ...(view.isDm && caps.attune && gear?.attuned && gear.attunementEligible === false
      ? [['reconcileAttunement', 'Riconcilia sintonia']] : []),
    ...(view.isDm && gear?.canAttestItemCurse ? [['attestItemCurse', 'Registra maledizione attestata']] : []),
    ...(caps.offer && transfers.length ? [['offer', 'Offri']] : []),
    ...(caps.drop ? [['drop', 'Lascia']] : []),
    ...(view.isDm && item.properties.some((p) => p.id) ? [['identify', 'Gestisci rivelazioni']] : []),
    ...(caps.offer && item.quantity > 1 ? [['split', 'Separa quantità']] : []),
    ...(caps.offer && sources.length ? [['merge', 'Unisci quantità']] : []),
    ...(view.isDm && gear?.charges && !lastCharge && !gear?.chargesDisabled ? [['charges', 'Correggi cariche']] : []),
    ...(view.isDm && caps.use && recharge?.available ? [['recharge', 'Attesta la ricarica']] : []),
    ...(view.isDm
      ? [
          ['custom', 'Personalizza'],
          ['correct', 'Correggi quantità'],
          ...(!item.reference ? [['save', 'Salva definizione']] : []),
        ]
      : []),
  ]);
  $effect(() => {
    const ref = item.reference,
      id = campaignId;
    detail = null;
    error = '';
    if (!ref || !expand) return;
    const ctl = new AbortController();
    readEntry(id, ref, undefined, ctl.signal)
      .then((data) => {
        if (!ctl.signal.aborted) detail = data;
      })
      .catch((e) => {
        if (!ctl.signal.aborted) error = builderError(e, 'Definizione non disponibile.');
      });
    return () => ctl.abort();
  });
  $effect(() => {
    const base = { itemId: item.id, expectedItemRevision: item.revision };
    let op: Op | null = null;
    const override = exception && view.isDm && reason.trim() ? { overrideReason: reason.trim() } : {};
    if (action === 'equip' && (!exception || override.overrideReason))
      op = { kind: 'equip', itemId: item.id, equipped: !gear?.equipped, ...override };
    if (action === 'holdAllocation' && weapon?.allocation?.armor != null)
      op = { kind: 'holdAllocatedWeapon', itemId: item.id, held: !weapon.allocation.held };
    if (
      action === 'attune' &&
      (gear?.attuned || override.overrideReason || (gear?.attunementEligible !== false && (!gear?.requiresConfirmation || attest))) &&
      (!exception || override.overrideReason)
    )
      op = {
        kind: 'attune',
        itemId: item.id,
        attuned: !gear?.attuned,
        restId: gear?.attunementRestId ?? restId,
        confirmRequirement: attest,
        ...override,
      };
    if (action === 'reconcileAttunement' && view.isDm && reason.trim()) {
      op = {kind: 'attune', itemId: item.id, attuned: true, overrideReason: reason.trim()};
    }
    if (action === 'recharge' && recharge?.available && occurrence != null && Number.isInteger(occurrence)
      && occurrence > recharge.lastOccurrence && occurrence <= 0xffffffff) {
      const command = { kind: 'rechargeItem', itemId: item.id, event: recharge.event, occurrence };
      if ('amount' in recharge) {
        op = command;
      } else if (result != null && Number.isInteger(result) && result >= recharge.minimum && result <= recharge.maximum) {
        op = { ...command, physicalTotal: result };
      }
    }
    if (action === 'invokeTimed' && timedEffect?.available && attest)
      op = { kind: 'invokeItemEffect', itemId: item.id,
        selection: { presence: timedEffect.presence, expectedTurn: timedEffect.expectedTurn, confirmAction: true } };
    if (action === 'dismissTimed' && timedEffect?.canDismiss)
      op = { kind: 'dismissItemEffect', itemId: item.id };
    if (action === 'timedDawn' && timedEffect?.pendingDawn && view.isDm && occurrence != null
      && Number.isInteger(occurrence) && occurrence > timedEffect.dawnOccurrence && occurrence <= 0xffffffff)
      op = { kind: 'attestItemEffectDawn', itemId: item.id, occurrence };
    if (action === 'lastCharge' && lastCharge && (!lastCharge.table || view.isDm)
      && (!lastCharge.sides || (result != null && Number.isInteger(result) && result >= 1 && result <= lastCharge.sides))
      && (!lastRecovery || (recovered != null && Number.isInteger(recovered) && recovered >= lastRecovery.minimum && recovered <= lastRecovery.maximum))
      && (!requiresTableOutcome || reason.trim())) {
      op = { kind: 'resolveLastCharge', itemId: item.id,
        ...(lastCharge.sides && { physicalTotal: result }),
        ...(lastRecovery && { recoveryTotal: recovered }),
        ...(requiresTableOutcome && { tableOutcome: reason.trim() }),
      };
    }
    if (action === 'study' && study && attest) {
      const removed = study.removals.find((spell) => referenceKey(spell.reference) === studyRemoved);
      const prepared = study.candidates.find((spell) => referenceKey(spell.reference) === studyPrepared);
      if (removed && prepared) op = { kind: 'studySpellbook', itemId: item.id,
        class: study.class, removed: removed.reference, prepared: prepared.reference, studyConfirmed: true };
    }
    if (action === 'copySpellbook')
      op = spellbookCopyOperation(item, view.isDm, {
        key: copyKey, completedMinutes: copyMinutes, payment: view.isDm ? copyPayment : 'wallet', reason, confirmed: attest,
      });
    if (action === 'attestItemCurse' && view.isDm && gear?.canAttestItemCurse && reason.trim() && attest) {
      op = {kind: 'attestItemCurse', itemId: item.id, itemRevision: item.revision, reason: reason.trim()};
    }
    if (
      action === 'use' &&
      quantity &&
      quantity > 0 &&
      (!gear?.healingRoll || result) &&
      (!gear?.restoresSpellSlot || resource)
    )
      op = {
        kind: 'useItem',
        itemId: item.id,
        amount: quantity,
        ...(result != null && { healingRoll: result }),
        ...(resource && { resourceId: resource }),
      };
    if (action === 'openPackage' && caps.use && item.fixedPackage && quantity != null &&
      Number.isSafeInteger(quantity) && quantity > 0 && quantity <= item.quantity)
      op = { kind: 'openPackage', ...base, quantity };
    if (action === 'offer' && who && quantity && quantity <= item.quantity)
      op = { kind: 'offerItem', ...base, recipientId: who, quantity, reason };
    if (action === 'drop' && context.trim() && quantity && quantity <= item.quantity)
      op = { kind: 'dropItem', ...base, quantity, context };
    if (action === 'identify' && property && who)
      op = { kind: 'revealProperty', ...base, recipientId: who, propertyId: property, revealed: grant };
    if (action === 'correct' && quantity != null && quantity >= 0 && reason.trim())
      op = { kind: 'correctItem', ...base, quantity, reason };
    if (action === 'split' && quantity && quantity > 0 && quantity < item.quantity)
      op = { kind: 'splitStack', ...base, quantity };
    const source = sources.find((i) => i.id === mergeId);
    if (action === 'merge' && source)
      op = {
        kind: 'mergeStacks',
        ...base,
        sourceItemId: source.id,
        expectedSourceItemRevision: source.revision,
      };
    if (action === 'custom' && name.trim() && reason.trim())
      op = { kind: 'customizeItem', ...base, name, description, reason };
    if (
      action === 'charges' &&
      quantity != null &&
      maximum != null &&
      quantity >= 0 &&
      quantity <= maximum &&
      maximum > 0 &&
      reason.trim()
    )
      op = { kind: 'correctCharges', itemId: item.id, current: quantity, maximum, reason };
    if (action === 'save') op = { kind: 'saveDefinition', ...base };
    onChange(op);
  });
</script>

<div class="inv-fields">
  {#if item.description}<p class="inv-description">{item.description}</p>{/if}
  {#if weapon?.gripRequirement}
    <p class="shell-hint">{weapon.gripRequirement.whileMounted ? 'Per attaccare servono due mani fuori sella o una in sella.' : 'Per attaccare servono due mani.'}</p>
  {/if}
  {#if weapon?.options && weapon.options.length > 1}
    <label
      >Modalità dell’arma<select bind:value={technique}
        >{#each weapon.options as o, i}<option value={i}
            >{styleLabel(o)}{o.available ? '' : ' · indisponibile'}</option
          >{/each}</select
      ></label
    >
  {/if}
  <dl class="inv-facts">
    <div>
      <dt>Quantità disponibile</dt>
      <dd>{item.quantity}</dd>
    </div>
    {#if item.details?.weightLb != null}<div>
        <dt>{item.details.weightWhen === 'full' ? 'Peso a recipiente pieno' : 'Peso unitario'}</dt>
        <dd>{number.format(item.details.weightLb)} lb</dd>
      </div>{/if}
    {#if item.details?.value}<div>
        <dt>{item.details.value.period === 'day' ? 'Prezzo al giorno' : 'Valore indicativo'}</dt>
        <dd>
          {number.format(item.details.value.amount)}
          {coins.find((c) => c.id === item.details?.value?.denomination)?.short}
        </dd>
      </div>{/if}
    {#if item.details?.origin}<div>
        <dt>Provenienza</dt>
        <dd>{item.details.origin.label}</dd>
      </div>{/if}
    {#if gear?.equipped}<div>
        <dt>Equipaggiamento</dt>
        <dd>Equipaggiato</dd>
      </div>{/if}
    {#if gear?.attuned && gear.attunementEligible !== false}<div>
        <dt>Sintonia</dt>
        <dd>In sintonia</dd>
      </div>{/if}
    {#if gear?.charges}<div>
        <dt>Cariche</dt>
        <dd>{gear.charges.current ?? 'Da riconciliare'} / {gear.charges.maximum}</dd>
      </div>{/if}
    {#if attack != null}<div>
        <dt>A colpire</dt>
        <dd>{attack >= 0 ? '+' : ''}{attack}</dd>
      </div>{/if}
    {#if damage.length}<div>
        <dt>Danni</dt>
        <dd>{damage.map((d) => d.formula + ' ' + d.damageType).join(' · ')}</dd>
      </div>{/if}
    {#if weapon?.abilities.length}<div>
        <dt>Caratteristica</dt>
        <dd>
          {weapon.abilities.map((a) => (a === 'str' ? 'Forza' : a === 'dex' ? 'Destrezza' : a)).join(' o ')}
        </dd>
      </div>{/if}
    {#if weapon?.proficient != null}<div>
        <dt>Competenza</dt>
        <dd>{weapon.proficient ? 'Competente' : 'Senza competenza'}</dd>
      </div>{/if}
    {#if weapon?.properties.length}<div>
        <dt>Proprietà</dt>
        <dd>{weapon.properties.map((p) => p.name).join(' · ')}</dd>
      </div>{/if}
    {#if weapon?.mastery}<div>
        <dt>Maestria applicabile</dt>
        <dd>{weapon.mastery.name}</dd>
      </div>{/if}
    {#if weapon?.reachFeet}<div>
        <dt>Portata</dt>
        <dd>{weapon.reachFeet} piedi</dd>
      </div>{/if}
    {#if weapon?.rangeFeet}<div>
        <dt>Gittata</dt>
        <dd>{[weapon.rangeFeet, weapon.longRangeFeet].filter(Boolean).join(' / ')} piedi</dd>
      </div>{/if}
    {#if gear?.recharge}<div>
        <dt>Recupero delle cariche</dt>
        <dd>{rechargeNames[gear.recharge] ?? gear.recharge}</dd>
      </div>{/if}
    {#if gear?.attunementRequirement}<div>
        <dt>Requisito di sintonia</dt>
        <dd>{gear.attunementRequirement}</dd>
      </div>{/if}
    {#if gear?.attunementEligible === false}<div>
        <dt>Sintonia</dt><dd>Requisito da verificare sulla scheda</dd>
      </div>{/if}
    {#each item.properties as p}<div>
        <dt>{p.label}</dt>
        <dd>{p.value ?? 'Disponibile'}</dd>
      </div>{/each}
  </dl>
  {#if weapon?.mastery?.description || weapon?.properties.some((p) => p.description)}
    <details class="inv-disclosure">
      <summary>Proprietà e maestrie dell’arma</summary>
      {#each [...(weapon?.properties ?? []), weapon?.mastery].filter((p) => p?.description) as p}{#if p}<h3>
            {p.name}
          </h3>
          <p class="inv-description">{p.description}</p>{/if}{/each}
    </details>
  {/if}
  {#if favorite && onFavorite}<button
      type="button"
      class="inv-link"
      aria-pressed={marked}
      onclick={() => onFavorite?.(favorite!)}
      >{marked ? 'Rimuovi dai preferiti offensivi' : 'Aggiungi ai preferiti offensivi'}</button
    >{/if}
  {#if item.reference}<details class="inv-disclosure" bind:open={expand}>
      <summary><Icon name="book-open" size={16} />Voce del Compendium</summary>
      {#if detail}
        {#each detail.illustrations ?? [] as illustration, index}{@const src = authorizedIllustrationUrl(
            campaignId,
            detail,
            index,
            illustration.url,
          )}{#if src}<img class="inv-art" {src} alt={illustration.alt} loading="lazy" />{/if}{/each}
        <h3>{detail.name}</h3>
        {#if detail.description}<p class="inv-description">{detail.description}</p>{/if}<EntryFacts
          data={detail.data}
          language={detail.language}
        />
      {:else}<p role="status">{error || 'Caricamento…'}</p>{/if}
    </details>{/if}
  {#if gear?.chargeReconciliationRequired}<p class="inv-notice">
      Le cariche precedenti richiedono l’attribuzione del Dungeon Master a questo esemplare.
    </p>{/if}
  {#if lastCharge}<p class="inv-notice">L’ultima carica richiede una risoluzione.</p>{/if}
  {#if gear?.chargesDisabled}<p class="inv-notice">La proprietà a cariche dell’esemplare è esaurita.</p>{/if}
  {#if gear?.magicallySuppressed}<p class="inv-notice">Proprietà magiche sospese.</p>{/if}
  {#if timedEffect?.pendingDawn}<p class="inv-notice">L’effetto torna disponibile all’alba.</p>{/if}
  {#each gear?.warnings ?? [] as warning}<p class="inv-notice">{warning}</p>{/each}
  {#if gear?.spellbookRecording?.copiedSpells.length}
    <details class="inv-disclosure">
      <summary>Incantesimi trascritti</summary>
      <ul>
        {#each gear.spellbookRecording.copiedSpells as spell (referenceKey(spell.reference))}
          <li>{spell.name} · Livello {spell.spellLevel}</li>
        {/each}
      </ul>
    </details>
  {/if}
  {#snippet actionButton(key: string, title: string)}
    <button
      type="button"
      class="shell-button"
      aria-pressed={action === key}
      onclick={() => {
        action = key;
        exception = false;
        attest = false;
        reason = '';
        result = undefined;
        recovered = undefined;
        occurrence = key === 'timedDawn' && timedEffect ? timedEffect.dawnOccurrence + 1
          : recharge ? recharge.lastOccurrence + 1 : undefined;
        attest = false;
        studyRemoved = '';
        studyPrepared = '';
        if (key === 'copySpellbook') chooseCopy('');
        quantity =
          key === 'correct' ? item.quantity : key === 'charges' ? (gear?.charges?.current ?? undefined) : 1;
        maximum = gear?.charges?.maximum;
        name = item.apparentName ?? '';
        description = item.apparentDescription ?? '';
      }}>{title}</button
    >
  {/snippet}
  <div class="inv-actions">
    {#each choices.filter(([key]) => !administrative.has(key)) as [key, title]}{@render actionButton(
        key,
        title,
      )}{/each}
  </div>
  {#if view.isDm}<details class="inv-disclosure">
      <summary>Gestione del Dungeon Master</summary>
      <div class="inv-actions">
        {#each choices.filter(([key]) => administrative.has(key)) as [key, title]}{@render actionButton(
            key,
            title,
          )}{/each}
      </div>
    </details>{/if}
  {#if action === 'offer' || action === 'identify'}<label
      >Destinatario<select bind:value={who}
        ><option value="">Scegli un personaggio</option
        >{#each action === 'offer' ? transfers : view.recipients as r}<option value={r.id}>{r.name}</option
          >{/each}</select
      ></label
    >{/if}
  {#if ['use', 'openPackage', 'drop', 'offer', 'correct', 'split', 'charges'].includes(action)}
    <label
      >{action === 'charges'
        ? 'Cariche attuali'
        : action === 'correct'
          ? 'Quantità risultante'
          : gear?.charges && action === 'use'
            ? 'Cariche da spendere'
            : action === 'openPackage'
              ? 'Pacchi da aprire'
              : 'Quantità'}<input
        type="number"
        step="1"
        inputmode="numeric"
        min={['correct', 'charges'].includes(action) ? 0 : 1}
        max={action === 'openPackage' ? item.quantity : undefined}
        bind:value={quantity}
      /></label
    >
  {/if}
  {#if action === 'drop'}<label
      >Luogo o contenitore<input
        bind:value={context}
        maxlength="160"
        placeholder="Ai piedi del santuario"
      /></label
    >{/if}
  {#if action === 'merge'}<label
      >Seconda quantità da unire<select bind:value={mergeId}
        ><option value="">Scegli una quantità</option>{#each sources as i}<option value={i.id}
            >{i.name} × {i.quantity}</option
          >{/each}</select
      ></label
    >{/if}
  {#if action === 'custom'}<label>Nome visibile<input bind:value={name} maxlength="160" /></label><label
      >Descrizione visibile<textarea rows="2" bind:value={description}></textarea></label
    >{/if}
  {#if action === 'charges'}<label
      >Massimo di cariche<input type="number" min="1" step="1" bind:value={maximum} /></label
    >{/if}
  {#if action === 'invokeTimed' && timedEffect}
    <label class="inv-check"><input type="checkbox" bind:checked={attest} />
      Confermo di {timedPresence[timedEffect.presence]} l’oggetto e di usare l’{timedAction}.</label>
  {/if}
  {#if action === 'timedDawn' && timedEffect}
    <label>Progressivo dell’alba<input type="number" min={timedEffect.dawnOccurrence + 1}
      max="4294967295" step="1" bind:value={occurrence} /></label>
  {/if}
  {#if action === 'recharge' && recharge}
    <label>{rechargeNames[recharge.event]} · Progressivo dell’evento<input
      type="number" min={recharge.lastOccurrence + 1} max="4294967295" step="1" bind:value={occurrence} /></label>
    {#if 'amount' in recharge}
      <p>Cariche previste dalla fonte: {recharge.amount}</p>
    {:else}
      {@const formula = recharge.roll}
      {@const bonus = formula.bonus === 0 ? '' : formula.bonus > 0 ? ` + ${formula.bonus}` : ` − ${-formula.bonus}`}
      <label>Totale del tiro fisico ({formula.count}d{formula.sides}{bonus})<input
        type="number" min={recharge.minimum} max={recharge.maximum} step="1" bind:value={result} /></label>
    {/if}
  {/if}
  {#if action === 'lastCharge' && lastCharge}
    {#if lastCharge.sides}<label>Risultato del tiro fisico (d{lastCharge.sides})<input
      type="number" min="1" max={lastCharge.sides} step="1" bind:value={result} /></label>{/if}
    {#if lastRecovery}
      {@const formula = lastRecovery.roll}
      {@const bonus = formula.bonus === 0 ? '' : formula.bonus > 0 ? ` + ${formula.bonus}` : ` − ${-formula.bonus}`}
      <label>Totale del tiro di recupero ({formula.count}d{formula.sides}{bonus})<input
        type="number" min={lastRecovery.minimum} max={lastRecovery.maximum} step="1" bind:value={recovered} /></label>
    {/if}
    {#if requiresTableOutcome}<label>Esito deciso al tavolo<textarea rows="2" maxlength="500" bind:value={reason}></textarea></label>{/if}
  {/if}
  {#if action === 'study' && study}
    {#if (gear?.spellbookStudy?.length ?? 0) > 1}
      <label>Classe<select value={referenceKey(study.class)} onchange={(event) => {
        studyClass = event.currentTarget.value;
        studyRemoved = '';
        studyPrepared = '';
      }}>
        {#each gear?.spellbookStudy ?? [] as plan}<option value={referenceKey(plan.class)}>{plan.className}</option>{/each}
      </select></label>
    {/if}
    <label>Incantesimo da sostituire<select bind:value={studyRemoved}>
      <option value="">Scegli un incantesimo preparato</option>
      {#each study.removals as spell}<option value={referenceKey(spell.reference)}>{spell.name}</option>{/each}
    </select></label>
    <label>Incantesimo dal grimorio<select bind:value={studyPrepared}>
      <option value="">Scegli una magia da preparare</option>
      {#each study.candidates as spell}<option value={referenceKey(spell.reference)}>{spell.name}</option>{/each}
    </select></label>
    <label class="inv-check"><input type="checkbox" bind:checked={attest} />Ho impugnato e studiato il grimorio per un minuto.</label>
    <p>La sostituzione consuma una carica dell’esemplare.</p>
  {/if}
  {#if action === 'copySpellbook' && copyOptions.length}
    <label>Incantesimo e grimorio di origine<select value={copyKey} onchange={(event) => chooseCopy(event.currentTarget.value)}>
      <option value="">Scegli un incantesimo</option>
      {#each copyOptions as option (spellbookCopyKey(option))}
        <option value={spellbookCopyKey(option)}>{option.name} · {option.sourceName}{option.mode === 'backup' ? ' · Copia di riserva' : ''}</option>
      {/each}
    </select></label>
    {#if copy}
      <dl class="inv-facts">
        <div><dt>Tempo richiesto</dt><dd>{number.format(copy.minutes)} min</dd></div>
        <div><dt>Costo previsto</dt><dd>{coinSummary(copy.cost)}</dd></div>
        {#if !view.isDm}<div><dt>Pagamento</dt><dd>{copy.walletAffordable ? 'Dalla borsa' : 'Saldo della borsa insufficiente'}</dd></div>{/if}
      </dl>
      <label>Minuti completati<input type="number" inputmode="numeric" min={copy.minutes} max="4294967295" step="1" bind:value={copyMinutes} /></label>
      {#if view.isDm}
        <label>Pagamento<select bind:value={copyPayment}>
          <option value="">Scegli come registrare il costo</option>
          <option value="wallet" disabled={!copy.walletAffordable}>{copy.walletAffordable ? 'Dalla borsa' : 'Dalla borsa · saldo insufficiente'}</option>
          <option value="attestedMaterials">Materiali già consumati al tavolo</option>
        </select></label>
        {#if copyPayment === 'attestedMaterials'}
          <label>Motivazione<input maxlength="240" bind:value={reason} /></label>
        {/if}
      {/if}
      <label class="inv-check"><input type="checkbox" bind:checked={attest} />Confermo che il personaggio ha completato la trascrizione.</label>
    {/if}
  {/if}
  {#if view.isDm && ['attune', 'equip'].includes(action)}<label class="inv-check"
      ><input type="checkbox" bind:checked={exception} />Applica un’eccezione del Dungeon Master</label
    >{/if}
  {#if exception || ['offer', 'correct', 'custom', 'charges', 'reconcileAttunement', 'attestItemCurse'].includes(action)}<label
      >Motivazione<input bind:value={reason} maxlength="240" /></label
    >{/if}
  {#if action === 'attestItemCurse'}
    <label class="inv-check"><input type="checkbox" bind:checked={attest} /> La maledizione è ancora attiva sul personaggio.</label>
  {/if}
  {#if action === 'attune' && !gear?.attuned && !exception && gear?.requiresConfirmation}<label class="inv-check"
      ><input type="checkbox" bind:checked={attest} />Confermo le condizioni di sintonia al tavolo.</label
    >{/if}
  {#if action === 'use'}
    {#if gear?.restoresSpellSlot}<label
        >Slot da recuperare<select bind:value={resource}
          ><option value="">Scegli uno slot speso</option
          >{#each resources.filter((r) => (r.kind === 'spellSlot' || r.kind === 'pactSlot') && (r.slotLevel ?? 0) <= 3 && r.maximum > r.current) as r}<option
              value={r.id}>{resourceName(r)} · {r.current}/{r.maximum}</option
            >{/each}</select
        ></label
      >{/if}
    {#if gear?.healingRoll}<label
        >Cura tirata al tavolo ({gear.healingRoll.count}d{gear.healingRoll.sides} + {gear.healingRoll
          .bonus})<input type="number" inputmode="numeric" min="1" bind:value={result} /></label
      >{/if}
    {#if quantity}<div class="inv-fact">
        <span>{gear?.charges ? 'Cariche risultanti' : 'Quantità risultante'}</span><strong
          >{(gear?.charges?.current ?? item.quantity) - quantity}</strong
        >
      </div>{/if}
  {/if}
  {#if action === 'identify'}<label
      >Proprietà<select bind:value={property}
        ><option value="">Scegli una proprietà</option>{#each item.properties.filter((p) => p.id) as p}<option
            value={p.id}>{p.label}</option
          >{/each}</select
      ></label
    >
    {#if property && who}<small
        >{item.properties.find((p) => p.id === property)?.revealedTo?.includes(who)
          ? 'La proprietà è già rivelata a questo personaggio.'
          : 'La proprietà è riservata per questo personaggio.'}</small
      >{/if}
    <div class="inv-tabs">
      <button type="button" aria-pressed={grant} onclick={() => (grant = true)}>Rivela</button><button
        type="button"
        aria-pressed={!grant}
        onclick={() => (grant = false)}>Revoca</button
      >
    </div>{/if}
</div>
