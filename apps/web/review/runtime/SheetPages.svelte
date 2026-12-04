<script lang="ts">
  import Icon from '../../src/ui/Icon.svelte';
  import FavoriteToggle from '../../src/game/runtime/FavoriteToggle.svelte';
  import PoolCounter from '../../src/game/runtime/PoolCounter.svelte';
  import { capabilityPools, classSummary, inventory, poolBalance, spells, restNames, recoveryAmount, shapeConversionKey, type Pool, type Rest } from './capabilities';
  import { findAttackFavorite } from './favorites';
  import { abilities, modifier, proficiencyBonus, signed } from './fixture';

  let { page, multiclass, many, balances, rest, characterName = 'Iria Valcorvo', hp = 38, maxHp = 45, favoriteIds, oninspect, onbalances, ontogglefavorite }: {
    page: 'magic' | 'inventory' | 'profile';
    multiclass: boolean;
    many: boolean;
    balances: Record<string, number>;
    rest: Rest | null;
    characterName?: string;
    hp?: number;
    maxHp?: number;
    favoriteIds: readonly string[];
    oninspect: (name: string, opener?: HTMLButtonElement, spellSlot?: Pool) => void;
    onbalances: (changes: Record<string, number>) => void;
    ontogglefavorite: (id: string, opener: HTMLButtonElement) => void;
  } = $props();

  const pools = $derived(capabilityPools(multiclass, many));
  const ordinarySlots = $derived(pools.filter(pool => pool.kind === 'slot'));
  const pactSlot = $derived(pools.find(pool => pool.kind === 'pact'));
  const lifeDice = $derived(pools.filter(pool => pool.kind === 'die'));
  const visibleSpells = $derived(spells.filter(spell => (!spell.pact || multiclass) && (!spell.druidFive || !multiclass)));
  const spellLevels = { I: 1, II: 2, III: 3 } as const;
  const weapons = inventory.flatMap(item => {
    const favorite = findAttackFavorite(item.name);
    return favorite ? [{ item, favorite }] : [];
  });
  const equipment = inventory.filter(item => !weapons.some(weapon => weapon.item.name === item.name));
  const castingSources = [
    { name: 'Druido', ability: abilities.find(ability => ability.code === 'SAG')! },
    { name: 'Warlock', ability: abilities.find(ability => ability.code === 'CAR')! },
  ];
  const constitution = modifier(abilities.find(ability => ability.code === 'COS')!.score);
  let localRest = $state<Rest | null>(null);
  let shownRest = $derived(localRest ?? rest ?? 'short');
  let dieName = $state('');
  let roll = $state<number | undefined>();
  const availableDice = $derived(lifeDice.filter(pool => poolBalance(pool, balances) > 0));
  const selectedDie = $derived(availableDice.find(pool => pool.name === dieName) ?? availableDice[0]);
  const dieMax = $derived(selectedDie?.faces === 'd10' ? 10 : 8);
  const hasRoll = $derived(roll !== undefined && Number.isInteger(roll) && roll >= 1 && roll <= dieMax);
  const healing = $derived(hasRoll && roll !== undefined ? Math.min(Math.max(0, maxHp - hp), Math.max(0, roll + constitution)) : 0);

  const shape = $derived(pools.find(pool => pool.name === 'Forma Selvatica'));
  const slotOne = $derived(ordinarySlots[0]);
  const conversionAvailable = $derived((balances[shapeConversionKey] ?? 1) > 0);
  let slotName = $state('');
  const availableSlots = $derived(ordinarySlots.filter(pool => poolBalance(pool, balances) > 0));
  const selectedSlot = $derived(availableSlots.find(pool => pool.name === slotName) ?? availableSlots[0]);
  const toShape = $derived(!!shape && poolBalance(shape, balances) === 0 && !!selectedSlot);
  const toSlot = $derived(shownRest === 'long' && !!shape && !!slotOne && poolBalance(shape, balances) > 0
    && poolBalance(slotOne, balances) < slotOne.max && conversionAvailable);
  let conversionStatus = $state('');
  let recoveryHeading = $state<HTMLHeadingElement>();

  $effect(() => {
    if (page === 'profile' && rest && recoveryHeading) {
      recoveryHeading.focus({ preventScroll: true });
      recoveryHeading.scrollIntoView({ block: 'nearest', behavior: 'instant' });
    }
    localRest = null;
  });

  function selectRest(next: Rest) {
    localRest = next;
    conversionStatus = '';
  }

  function convertToShape() {
    if (multiclass || !toShape || !shape || !selectedSlot) return;
    onbalances({ [shape.name]: 1, [selectedSlot.name]: poolBalance(selectedSlot, balances) - 1 });
    conversionStatus = 'Hai recuperato 1 uso di Forma Selvatica.';
  }

  function convertToSlot() {
    if (multiclass || !toSlot || !shape || !slotOne) return;
    onbalances({ [shape.name]: poolBalance(shape, balances) - 1, [slotOne.name]: poolBalance(slotOne, balances) + 1, [shapeConversionKey]: 0 });
    conversionStatus = 'Hai recuperato 1 slot ordinario di 1° livello.';
  }
</script>

{#snippet levelHeading(pool: Pool)}
  {@const current = poolBalance(pool, balances)}
  <h3 class="level-bar">
    <button type="button" class="slot-counter" aria-haspopup="dialog"
      aria-label={`Gestisci ${pool.name}, ${current} di ${pool.max} disponibili`}
      onclick={event => oninspect(pool.name, event.currentTarget)}>
      <span>{pool.kind === 'pact' ? 'Magia del Patto ·' : 'Livello'} {pool.level}</span>
      <PoolCounter {pool} {current} icon={pool.kind === 'pact' ? 'spell-slot' : 'slot-diamond'} />
    </button>
  </h3>
{/snippet}

{#snippet spellList(level: number, pool?: Pool)}
  <ul class="lookup-list">
    {#each visibleSpells.filter(spell => spell.level === level && (level === 0 || !!spell.pact === (pool?.kind === 'pact'))) as spell (spell.name)}
      {@const favorite = level === 0 ? findAttackFavorite(spell.name, multiclass) : undefined}
      <li class="lookup-row">
        <button type="button" class="lookup" aria-haspopup="dialog"
          onclick={event => oninspect(spell.name, event.currentTarget, pool)}>
          <span class="lookup-icon"><Icon name={spell.icon} size={19} /></span>
          <span class="lookup-main"><span class="lookup-name">{spell.name}</span><small>{spell.source}</small></span>
          <span class="lookup-note">{spell.feature}</span>
          {#if !favorite}<Icon name="chevron-right" size={15} />{/if}
        </button>
        {#if favorite}
          <FavoriteToggle opensDetail name={spell.name} active={favoriteIds.includes(favorite.id)} ontoggle={opener => ontogglefavorite(favorite.id, opener)} />
        {/if}
      </li>
    {/each}
  </ul>
{/snippet}

{#snippet recovery()}
  <section class="recovery" aria-labelledby="rest-heading">
    <div class="section-top rest-top">
      <div>
        <h2 id="rest-heading" bind:this={recoveryHeading} tabindex="-1">{restNames[shownRest]}</h2>
        <p>Recuperi di {characterName}</p>
      </div>
      <div class="segments" aria-label="Tipo di riposo">
        <button type="button" aria-pressed={shownRest === 'short'} onclick={() => selectRest('short')}>
          <Icon name="rest-short" size={16} /> Breve
        </button>
        <button type="button" aria-pressed={shownRest === 'long'} onclick={() => selectRest('long')}>
          <Icon name="rest-long" size={16} /> Lungo
        </button>
      </div>
    </div>
    <div class="rest-layout">
      <section class="rest-ledger" aria-labelledby="automatic-heading">
        <h3 id="automatic-heading">Recuperi automatici</h3>
        <dl class="recoveries">
          {#each pools.filter(pool => pool.rest.includes(shownRest)) as pool (pool.name)}
            {@const amount = recoveryAmount(pool, shownRest, balances)}
            <div class="recovery-row">
              <dt>{pool.name}{#if pool.name === 'Dadi Vita'} · d8{/if}<small>{pool.source}</small></dt>
              <dd>{#if amount > 0}<strong>+{amount}</strong> <span>{poolBalance(pool, balances) + amount}/{pool.max}</span>{:else}<span>Al massimo</span>{/if}</dd>
            </div>
          {/each}
          {#if shownRest === 'long'}
            <div class="recovery-row"><dt>Punti Ferita<small>Riposo lungo</small></dt><dd>{#if hp < maxHp}<strong>+{maxHp - hp}</strong> <span>{maxHp}/{maxHp}</span>{:else}<span>Al massimo</span>{/if}</dd></div>
          {/if}
        </dl>
        <p class="support">{shownRest === 'short' ? 'I privilegi recuperano fino al proprio limite. Gli slot ordinari restano disponibili al saldo attuale.' : 'Ripristina i saldi fino alle rispettive capienze.'}</p>
      </section>
      <section class="rest-options" aria-labelledby="rest-options-heading">
        <h3 id="rest-options-heading">Scelte facoltative</h3>
        {#if shownRest === 'short'}
          <details class="option-detail">
            <summary><Icon name="hit-die-d8" size={18} /><span>Dadi Vita</span></summary>
            {#if selectedDie}
              <p>Durante il riposo puoi tirare fisicamente un dado disponibile e applicare il modificatore di Costituzione ({signed(constitution)}).</p>
              <div class="die-choices">
                <label for="rest-die-kind">Dado disponibile</label>
                <select id="rest-die-kind" value={selectedDie.name} onchange={(e) => { dieName = e.currentTarget.value; roll = undefined; }}>
                  {#each availableDice as pool (pool.name)}<option value={pool.name}>{pool.faces} · {poolBalance(pool, balances)}/{pool.max}</option>{/each}
                </select>
                <label for="rest-roll">Esito del dado</label>
                <input id="rest-roll" type="number" min="1" max={dieMax} step="1" bind:value={roll} />
              </div>
              {#if hasRoll}<p class="outcome" role="status">Anteprima · +{healing} PF</p>{/if}
              {#if roll !== undefined && !hasRoll}<p class="support">Inserisci un risultato tra 1 e {dieMax}.</p>{/if}
            {:else}
              <p>{characterName} ha esaurito i Dadi Vita.</p>
            {/if}
          </details>
        {/if}
        {#if !multiclass}
          <details class="option-detail">
            <summary><Icon name="refresh-cw" size={17} /><span>Rinascita Selvatica</span></summary>
            {#if toShape && selectedSlot && shape}
              <p>Con Forma Selvatica esaurita puoi consumare uno slot per recuperare un uso.</p>
              <div class="die-choices">
                <label for="conversion-slot">Slot da consumare</label>
                <select id="conversion-slot" value={selectedSlot.name} onchange={(e) => slotName = e.currentTarget.value}>
                  {#each availableSlots as pool (pool.name)}<option value={pool.name}>Livello {pool.level} · {poolBalance(pool, balances)}/{pool.max}</option>{/each}
                </select>
              </div>
              <p class="support">Esito · Forma Selvatica 1/{shape.max} · Slot {selectedSlot.level} {poolBalance(selectedSlot, balances) - 1}/{selectedSlot.max}</p>
              <button type="button" class="shell-button" onclick={convertToShape}>Converti lo slot</button>
            {:else if toSlot && shape && slotOne}
              <p>Prima del recupero, puoi spendere un uso di Forma Selvatica per ripristinare uno slot di 1° livello. Questa conversione è disponibile una volta per riposo lungo.</p>
              <p class="support">Esito · Forma Selvatica {poolBalance(shape, balances) - 1}/{shape.max} · Slot I {poolBalance(slotOne, balances) + 1}/{slotOne.max}</p>
              <button type="button" class="shell-button" onclick={convertToSlot}>Converti un uso</button>
            {:else if conversionStatus === ''}
              <p>Per recuperare Forma Selvatica con uno slot, gli usi devono essere esauriti.</p>
              {#if shownRest === 'long' && !conversionAvailable}<p>Hai già convertito un uso in uno slot dal riposo lungo precedente.</p>{/if}
              {#if shownRest === 'long' && slotOne && poolBalance(slotOne, balances) >= slotOne.max}<p>Gli slot ordinari di 1° livello sono al massimo.</p>{/if}
            {/if}
            {#if conversionStatus}<p class="outcome" role="status">{conversionStatus}</p>{/if}
          </details>
        {:else if shownRest === 'long'}
          <p class="support">Questa progressione non prevede conversioni prima del recupero.</p>
        {/if}
        <p class="rest-authority"><Icon name="info" size={17} /><span>Il Dungeon Master dichiara il riposo e sceglie i personaggi che ne beneficiano.</span></p>
      </section>
    </div>
  </section>
{/snippet}

{#if page === 'magic'}
  <section class="sheet-domain magic-domain" aria-labelledby="magic-heading">
    <div class="chapter-opening"><h2 class="chapter-title" id="magic-heading">Magia</h2></div>
    <div class="casting-sources" aria-label="Statistiche di lancio">
      {#each castingSources.slice(0, multiclass ? 2 : 1) as source (source.name)}
        {@const bonus = modifier(source.ability.score) + proficiencyBonus}
        <section class="casting-source" aria-label={`Statistiche di lancio · ${source.name}`}>
          <div class="casting-heading"><Icon name="spell-slot" size={21} /><h3>{source.name}</h3></div>
          <dl class="metrics casting-metrics">
            <div><dt>Caratteristica</dt><dd>{source.ability.label}</dd></div>
            <div><dt>CD incantesimi</dt><dd>{8 + bonus}</dd></div>
            <div><dt>Attacco</dt><dd>{signed(bonus)}</dd></div>
          </dl>
        </section>
      {/each}
    </div>
    <div class="spellbook">
      <section class="spell-level" aria-labelledby="cantrips-heading">
        <div class="level-bar"><h3 id="cantrips-heading">Trucchetti</h3></div>
        {@render spellList(0)}
      </section>
      {#each ordinarySlots as pool (pool.name)}
        {#if pool.level}
          <section class="spell-level" aria-label={`Incantesimi di livello ${pool.level}`}>
            {@render levelHeading(pool)}
            {@render spellList(spellLevels[pool.level], pool)}
          </section>
        {/if}
      {/each}
      {#if pactSlot?.level}
        <section class="spell-level pact" aria-label="Magia del Patto">
          {@render levelHeading(pactSlot)}
          {@render spellList(spellLevels[pactSlot.level], pactSlot)}
          <p class="support pact-recovery"><Icon name="rest-short" size={15} /><Icon name="rest-long" size={15} /> Recupero dopo un riposo breve o lungo</p>
        </section>
      {/if}
    </div>
  </section>
{:else if page === 'inventory'}
  <section class="sheet-domain inventory-domain" aria-labelledby="inventory-heading">
    <div class="chapter-opening"><h2 class="chapter-title" id="inventory-heading">Inventario</h2></div>
    <aside class="domain-aside" aria-labelledby="purse-heading">
      <div class="purse">
        <div class="casting-heading"><Icon name="currency" size={21} /><h3 id="purse-heading">Borsa</h3></div>
        <dl class="recoveries currency">
          <div class="recovery-row"><dt>Platino</dt><dd>0</dd></div>
          <div class="recovery-row"><dt>Oro</dt><dd>38</dd></div>
          <div class="recovery-row"><dt>Electrum</dt><dd>0</dd></div>
          <div class="recovery-row"><dt>Argento</dt><dd>14</dd></div>
          <div class="recovery-row"><dt>Rame</dt><dd>6</dd></div>
        </dl>
      </div>
    </aside>
    <div class="domain-columns">
      <section class="weapon" aria-labelledby="weapon-heading">
        <div class="level-bar"><h3 id="weapon-heading">Armi in uso</h3></div>
        <ul class="weapon-list">
          {#each weapons as { item, favorite } (item.name)}
            <li class="weapon-card">
              <div class="weapon-title">
                <button type="button" class="weapon-lookup" aria-haspopup="dialog" onclick={() => oninspect(item.name)}>
                  <Icon name={item.icon} size={21} /><span class="lookup-main"><span class="lookup-name">{item.name}</span><small>{item.source}</small></span><Icon name="chevron-right" size={15} />
                </button>
                <FavoriteToggle opensDetail name={item.name} active={favoriteIds.includes(favorite.id)} ontoggle={opener => ontogglefavorite(favorite.id, opener)} />
              </div>
              <dl class="metrics weapon-metrics">
                <div><dt>A colpire</dt><dd>{favorite.checkLabel}</dd></div>
                <div><dt>Danno</dt><dd>{favorite.damage} {favorite.damageType}</dd></div>
                {#each item.parts?.filter(part => part.label === 'Versatile') ?? [] as part (part.label)}
                  <div><dt>{part.label}</dt><dd>{part.value}</dd></div>
                {/each}
                {#if multiclass}<div><dt>Maestria</dt><dd>Abbattere</dd></div>{/if}
              </dl>
            </li>
          {/each}
        </ul>
      </section>
      <section class="equipment" aria-labelledby="equipment-heading">
        <div class="level-bar"><h3 id="equipment-heading">Equipaggiamento</h3><span class="support">Quantità</span></div>
        <ul class="lookup-list">
          {#each equipment as item (item.name)}
            <li class="lookup-row"><button type="button" class="lookup" aria-haspopup="dialog" onclick={() => oninspect(item.name)}>
              <span class="lookup-icon"><Icon name={item.icon} size={19} /></span>
              <span class="lookup-main"><span class="lookup-name">{item.name}</span><small>{item.summary}</small></span>
              <span class="lookup-note quantity">{item.parts?.find(part => part.label === 'Quantità')?.value ?? '1'}</span>
              <Icon name="chevron-right" size={15} />
            </button></li>
          {/each}
        </ul>
      </section>
    </div>
  </section>
{:else}
  <div class="sheet-domain profile-domain">
    {#if rest}{@render recovery()}{/if}
    <section aria-labelledby="profile-heading">
      <h2 class="chapter-title" id="profile-heading">Profilo</h2>
      <div class="profile-layout">
        <div class="biography">
          <h3>{characterName}</h3>
          <p class="support">{classSummary(multiclass)}</p>
          <section aria-labelledby="story-heading">
            <h3 id="story-heading">Storia</h3>
            <p class="reading-prose">Iria conosce la via che il fiume seguiva prima della piena. Ogni inverno torna a cercarla sotto il ghiaccio. Conserva le carte che disegnò da apprendista, con il nome dei villaggi cancellati lasciato in fondo al foglio.</p>
          </section>
        </div>
        <div class="profile-core">
          <h3>Identità</h3>
          <dl class="recoveries identity">
            <div class="recovery-row"><dt>Specie e lignaggio</dt><dd>Elfa alta</dd></div>
            {#if multiclass}<div class="recovery-row"><dt>Sottoclasse</dt><dd>Circolo della Luna · Druido</dd></div>
              <div class="recovery-row"><dt>Deroga del Dungeon Master</dt><dd>Multiclasse Warlock con Carisma 8</dd></div>{/if}
            <div class="recovery-row"><dt>Livello totale</dt><dd>5</dd></div>
            <div class="recovery-row"><dt>Background</dt><dd>Guida</dd></div>
            <div class="recovery-row"><dt>Età</dt><dd>92 anni</dd></div>
            <div class="recovery-row"><dt>Aspetto</dt><dd>Capelli neri e mantello verde</dd></div>
            <div class="recovery-row"><dt>Allineamento</dt><dd>Neutrale buono</dd></div>
          </dl>
        </div>
      </div>
    </section>
    <div class="profile-notes">
      <section aria-labelledby="privacy-heading">
        <h3 id="privacy-heading">Visibilità</h3>
        <dl class="recoveries identity">
          <div class="recovery-row"><dt>Nome e ritratto</dt><dd>Compagni di campagna</dd></div>
          <div class="recovery-row"><dt>Dettagli della scheda e storia</dt><dd>Giocatrice e Dungeon Master</dd></div>
        </dl>
      </section>
    </div>
    {#if !rest}{@render recovery()}{/if}
  </div>
{/if}

<style>
  .sheet-domain { width: min(100%, 70rem); margin-inline-end: auto; }
  .section-top { padding-block-end: var(--space-3); border-block-end: 1px solid var(--border-strong); }
  .section-top h2 { margin: 0; font: var(--weight-regular) var(--section-size) / var(--section-line-height) var(--heading); }
  .section-top p { overflow-wrap: anywhere; margin: var(--space-1) 0 0; color: var(--muted); font-size: var(--control-size); }
  h3 { margin: 0; font: var(--weight-regular) var(--subsection-size) / var(--subsection-line-height) var(--heading); }
  .domain-columns, .rest-layout { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: clamp(2rem, 5vw, 4.5rem); }
  .domain-aside, .rest-ledger, .rest-options { min-width: 0; }
  .domain-aside { padding-block: var(--space-4); }
  .purse { display: flex; flex-wrap: wrap; gap: var(--space-3); align-items: center; border-block: 1px solid var(--border-strong); padding-block: var(--space-2); }
  .purse .currency { margin: 0; display: flex; flex: 1; justify-content: space-around; flex-wrap: wrap; gap: var(--space-2); }
  .currency .recovery-row { display: flex; flex-direction: column-reverse; gap: 0; border: 0; }
  .currency dt { color: var(--muted); font-size: var(--caption-size); }
  .currency dd { font-size: 1.4rem; }

  .support { color: var(--muted); font-size: var(--control-size); margin-block: var(--space-2) 0; }
  .level-bar { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: var(--space-1) var(--space-3); min-height: 3.2rem; padding-block: var(--space-1); border-block-end: 1px solid var(--border-strong); }
  .level-bar .support { margin: 0; }
  .casting-sources {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 20rem), 1fr));
    gap: var(--space-3);
    margin-block-start: var(--space-4);
  }
  .casting-source { padding: var(--space-3) 0; border-block: 1px solid var(--border-strong); }
  .casting-metrics dd { font-size: clamp(1.25rem, 2.5vw, 1.75rem); }
  .casting-metrics dt { padding-block-end: var(--space-1); }
  .casting-heading { display: flex; align-items: center; gap: var(--space-2); }
  .casting-heading :global(svg) { color: var(--accent); }
  .casting-source .casting-heading :global(svg) { color: var(--magic); }
  .spellbook { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); align-items: start; gap: var(--space-4) var(--space-6); margin-block-start: var(--space-4); }
  .spell-level .level-bar { min-height: 3.35rem; }
  .spell-level h3 { color: var(--accent); }
  .weapon, .equipment { min-width: 0; }
  .lookup-list, .weapon-list { list-style: none; margin: 0; padding: 0; }
  .lookup-row { display: flex; align-items: center; gap: var(--space-1); border-block-end: 1px solid var(--border); }
  .lookup {
    display: grid;
    grid-template-columns: 2rem minmax(0, 1fr) minmax(0, max-content) auto;
    gap: var(--space-1) var(--space-2);
    align-items: center;
    flex: 1;
    min-width: 0;
    min-height: var(--control-min);
    padding: var(--density-padding) var(--space-1);
    border: 0;
    border-radius: var(--radius-control);
    text-align: left;
    background: transparent;
    color: var(--muted);
  }
  .lookup:hover { background: var(--surface); }
  .lookup:focus-visible { outline-offset: -2px; }
  .lookup-icon { color: var(--accent); display: grid; place-items: center; }
  .magic-domain .lookup-icon { color: var(--magic); }
  .lookup-main { display: grid; gap: .14rem; min-width: 0; }
  .lookup-name { color: var(--ink); font: var(--weight-regular) 1.12rem / 1.2 var(--heading); overflow-wrap: anywhere; }
  .lookup small, .weapon-lookup small, .lookup-note { font-size: var(--caption-size); }
  .lookup-note { text-align: end; }
  .quantity { color: var(--ink); font-variant-numeric: var(--numeric); }
  .slot-counter {
    --pool-color: var(--magic);
    display: flex;
    width: 100%;
    flex-wrap: wrap;
    justify-content: space-between;
    align-items: center;
    gap: var(--space-2);
    min-height: var(--control-min);
    padding: 0;
    border: 0;
    background: transparent;
    color: inherit;
    font: inherit;
    text-align: start;
  }
  .slot-counter:hover { color: var(--ink); }
  .slot-counter :global(.counter) { font-family: var(--sans); }
  .pact .level-bar { border-color: color-mix(in srgb, var(--magic) 62%, var(--border)); }
  .pact-recovery { display: flex; flex-wrap: wrap; gap: var(--space-1); align-items: center; }
  .metrics { display: flex; flex-wrap: wrap; gap: var(--space-2) var(--space-4); margin: var(--space-2) 0 0; }
  .casting-metrics { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: var(--space-2); }
  .weapon-metrics { display: grid; grid-template-columns: repeat(auto-fit, minmax(6.5rem, 1fr)); }
  .metrics dt { color: var(--muted); font-size: var(--caption-size); }
  .metrics dd { margin: 0; font-weight: var(--weight-semibold); font-variant-numeric: var(--numeric); }
  .weapon-list { display: grid; gap: var(--space-2); margin-block-start: var(--space-2); }
  .weapon-card { padding-block: var(--space-2) var(--space-4); border-bottom: 1px solid var(--border); }
  .weapon-metrics dd { font-size: 1.125rem; }
  .weapon-title { display: flex; align-items: center; gap: var(--space-2); }
  .weapon-lookup {
    flex: 1;
    display: grid;
    grid-template-columns: 2rem minmax(0, 1fr) auto;
    align-items: center;
    text-align: start;
    gap: var(--space-2);
    min-height: var(--control-min);
    min-width: 0;
    padding: var(--space-1);
    background: transparent;
    border: 0;
    border-radius: var(--radius-control);
    color: var(--muted);
  }
  .weapon-lookup:hover { background: var(--raised); }
  .weapon-lookup > :global(svg:first-child) { color: var(--accent); }
  .profile-layout { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: var(--space-6); margin-block-start: var(--space-5); }
  .biography > h3 { font-size: clamp(1.75rem, 3vw, 2.5rem); overflow-wrap: anywhere; }
  .biography section { margin-top: var(--space-5); }
  .biography .reading-prose { margin: var(--space-2) 0 0; max-width: 52ch; }
  .biography .reading-prose::first-letter { float: left; padding: .08em .12em 0 0; color: var(--accent); font: 3em/.8 var(--heading); }
  .profile-core .identity { max-width: 35rem; }
  .profile-notes { display: block; max-width: 52rem; margin-block-start: var(--space-5); }
  .profile-notes h3 { padding-block-end: var(--space-2); border-block-end: 1px solid var(--border-strong); }
  .profile-domain > * + * { margin-block-start: clamp(1.5rem, 4vw, 3rem); }
  .rest-top h2 { scroll-margin-block: 10rem 6rem; }
  .rest-top { display: flex; flex-wrap: wrap; justify-content: space-between; align-items: end; gap: var(--space-3); }
  .segments { display: flex; gap: var(--space-1); padding: .2rem; border: 1px solid var(--border); border-radius: var(--radius-control); }
  .segments button { display: flex; gap: var(--space-1); align-items: center; justify-content: center; padding-inline: var(--space-3); min-height: 2rem; background: transparent; color: var(--muted); border: 0; border-radius: var(--radius-control); font: var(--weight-medium) var(--control-size) / var(--control-line-height) var(--sans); }
  .segments button:hover { color: var(--ink); }
  .segments button[aria-pressed='true'] { background: var(--selection); color: var(--on-selection); }
  .rest-layout { padding-block-start: var(--space-4); grid-template-columns: repeat(2, minmax(0, 1fr)); }
  .recoveries { margin: var(--space-2) 0 0; }
  .recovery-row { display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: var(--space-2) var(--space-4); align-items: center; padding: var(--space-2) 0; border-bottom: 1px solid var(--border); }
  .recovery-row dt { font-weight: var(--weight-medium); }
  .recovery-row small { display: block; color: var(--muted); font-size: var(--caption-size); margin-block-start: .12rem; }
  .recovery-row dd { margin: 0; color: var(--ink); text-align: end; font-variant-numeric: var(--numeric); }
  .recovery-row dd span { color: var(--muted); font-size: var(--caption-size); }
  .recovery-row dd strong { padding-inline-end: var(--space-1); color: var(--positive, var(--accent)); }
  .identity .recovery-row { grid-template-columns: minmax(0, 1fr) minmax(0, 1.25fr); }
  .identity dt { color: var(--muted); }
  .option-detail { margin: var(--space-2) 0 0; border-block-end: 1px solid var(--border); padding-block-end: var(--space-2); }
  .option-detail summary { display: flex; align-items: center; gap: var(--space-2); min-height: var(--control-min); font-weight: var(--weight-medium); cursor: pointer; }
  .option-detail summary::after { content: '+'; margin-inline-start: auto; color: var(--accent); }
  .option-detail[open] summary::after { content: '−'; }
  .option-detail summary :global(svg) { color: var(--accent); }
  .option-detail p { margin-block: var(--space-2); font-size: var(--control-size); }
  .die-choices { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: var(--space-2); align-items: center; margin-block: var(--space-2); }
  .die-choices label { font-size: var(--control-size); }
  .die-choices :is(select, input) { padding: var(--space-1) var(--space-2); min-height: var(--control-min); border: 1px solid var(--border-strong); border-radius: var(--radius-control); background: var(--bg); color: var(--ink); }
  .outcome { color: var(--accent); }
  .rest-authority { display: flex; align-items: start; gap: var(--space-2); margin: var(--space-4) 0 0; padding-block-start: var(--space-2); color: var(--muted); font-size: var(--control-size); }
  .rest-authority :global(svg) { flex-shrink: 0; margin-top: .13rem; }
  @media (max-width: 48rem) {
    .domain-columns, .rest-layout, .profile-notes, .spellbook { grid-template-columns: minmax(0, 1fr); gap: var(--space-4); }
    .domain-aside { padding-block-start: 0; }
  }
  @media (max-width: 36rem) {
    .domain-aside .purse { display: block; }
    .purse .currency { display: grid; grid-template-columns: repeat(5, minmax(0, 1fr)); margin-block-start: var(--space-2); gap: var(--space-1); }
    .purse .currency dt { font-size: .75rem; }
    .profile-layout { grid-template-columns: minmax(0, 1fr); gap: var(--space-3); }

    .lookup { grid-template-columns: 1.5rem minmax(0, 1fr) auto; }
    .magic-domain .lookup > :global(svg) { grid-row: 1 / span 2; grid-column: 3; }
    .magic-domain .lookup-note { text-align: start; grid-row: 2; grid-column: 2; }
    .inventory-domain .lookup { grid-template-columns: 1.5rem minmax(0, 1fr) auto auto; }
  }
  @media (pointer: coarse) {
    .slot-counter, .segments button { min-height: var(--control-min); }
  }
</style>
