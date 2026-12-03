<script lang="ts">
  import Icon from '../../src/ui/Icon.svelte';
  import PoolCounter from './PoolCounter.svelte';
  import { capabilityPools, classSummary, inventory, poolBalance, spells, restNames, recoveryAmount, shapeConversionKey, type Pool, type Rest } from './capabilities';
  import portrait from './portrait.webp';

  let { page, multiclass, many, balances, rest, characterName = 'Iria Valcorvo', hp = 38, maxHp = 45, oninspect, onbalances }: {
    page: 'magic' | 'inventory' | 'profile';
    multiclass: boolean;
    many: boolean;
    balances: Record<string, number>;
    rest: Rest | null;
    characterName?: string;
    hp?: number;
    maxHp?: number;
    oninspect: (name: string) => void;
    onbalances: (changes: Record<string, number>) => void;
  } = $props();

  const pools = $derived(capabilityPools(multiclass, many));
  const ordinarySlots = $derived(pools.filter(pool => pool.kind === 'slot'));
  const pactSlot = $derived(pools.find(pool => pool.kind === 'pact'));
  const lifeDice = $derived(pools.filter(pool => pool.kind === 'die'));
  const visibleSpells = $derived(spells.filter(spell => (!spell.pact || multiclass) && (!spell.druidFive || !multiclass)));
  const spellLevels = ['I', 'II', 'III'] as const;
  let localRest = $state<Rest | null>(null);
  let shownRest = $derived(localRest ?? rest ?? 'short');
  let dieName = $state('');
  let roll = $state<number | undefined>();
  const availableDice = $derived(lifeDice.filter(pool => poolBalance(pool, balances) > 0));
  const selectedDie = $derived(availableDice.find(pool => pool.name === dieName) ?? availableDice[0]);
  const dieMax = $derived(selectedDie?.faces === 'd10' ? 10 : 8);
  const hasRoll = $derived(roll !== undefined && Number.isInteger(roll) && roll >= 1 && roll <= dieMax);
  const healing = $derived(hasRoll && roll !== undefined ? Math.min(Math.max(0, maxHp - hp), roll + 2) : 0);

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

{#snippet slotCounter(pool: Pool)}
  <button type="button" class="slot-counter" aria-label={`${pool.name}, ${poolBalance(pool, balances)} di ${pool.max} disponibili`} aria-haspopup="dialog" onclick={() => oninspect(pool.name)}>
    <span>{pool.kind === 'pact' ? `Slot del Patto · livello ${pool.level}` : 'Slot ordinari'}</span>
    <PoolCounter {pool} current={poolBalance(pool, balances)} icon={pool.kind === 'pact' ? 'spell-slot' : 'slot-diamond'} />
  </button>
{/snippet}

{#snippet spellList(level: number)}
  <ul class="lookup-list">
    {#each visibleSpells.filter(spell => spell.level === level) as spell (spell.name)}
      <li><button type="button" class="lookup" aria-haspopup="dialog" onclick={() => oninspect(spell.name)}>
        <span class="lookup-icon"><Icon name={spell.icon} size={19} /></span>
        <span class="lookup-main"><span class="lookup-name">{spell.name}</span><small>{spell.source}</small></span>
        <span class="lookup-note">{spell.feature}</span>
        <Icon name="chevron-right" size={15} />
      </button></li>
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
              <p>Durante il riposo puoi tirare fisicamente un dado disponibile e sommare il bonus di Costituzione (+2).</p>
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
              <p>Iria ha esaurito i Dadi Vita.</p>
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
          <p class="support">Iria non dispone di conversioni prima del recupero con questa progressione.</p>
        {/if}
        <p class="rest-authority"><Icon name="info" size={17} /><span>Il Dungeon Master dichiara il riposo e sceglie i personaggi che ne beneficiano.</span></p>
      </section>
    </div>
  </section>
{/snippet}

{#if page === 'magic'}
  <section class="sheet-domain magic-domain" aria-labelledby="magic-heading">
    <div class="section-top">
      <h2 id="magic-heading">Magia</h2>
    </div>
    <div class="domain-columns">
      <div class="domain-main">
        <section class="spell-level" aria-labelledby="cantrips-heading">
          <div class="level-bar"><h3 id="cantrips-heading">Trucchetti</h3><span class="support">Senza slot</span></div>
          {@render spellList(0)}
        </section>
        {#each ordinarySlots as pool, i (pool.name)}
          <section class="spell-level" aria-label={`Incantesimi di livello ${spellLevels[i]}`}>
            <div class="level-bar"><h3>Livello {spellLevels[i]}</h3>{@render slotCounter(pool)}</div>
            {@render spellList(i + 1)}
          </section>
        {/each}
      </div>
      <aside class="domain-aside" aria-labelledby="casting-heading">
        <section class="casting-stat">
          <h3 id="casting-heading">Incantatrice</h3>
          <div class="source-block">
            <h4>Druido</h4>
            <dl class="metrics">
              <div><dt>Caratteristica</dt><dd>Saggezza</dd></div>
              <div><dt>CD incantesimi</dt><dd>15</dd></div>
              <div><dt>Attacco</dt><dd>+7</dd></div>
            </dl>
          </div>
        </section>
        {#if pactSlot}
          <section class="pact" aria-labelledby="pact-heading">
            <h3 id="pact-heading">Magia del Patto</h3>
            <p class="support">Warlock 1 · Carisma</p>
            <dl class="metrics pact-metrics"><div><dt>CD incantesimi</dt><dd>10</dd></div><div><dt>Attacco</dt><dd>+2</dd></div></dl>
            {@render slotCounter(pactSlot)}
            <p class="support pact-recovery"><Icon name="rest-short" size={15} /><Icon name="rest-long" size={15} /> Dopo un riposo breve o lungo</p>
          </section>
        {/if}
      </aside>
    </div>
  </section>
{:else if page === 'inventory'}
  <section class="sheet-domain inventory-domain" aria-labelledby="inventory-heading">
    <div class="section-top"><h2 id="inventory-heading">Inventario</h2></div>
    <div class="domain-columns">
      <section class="domain-main" aria-labelledby="equipment-heading">
        <div class="level-bar"><h3 id="equipment-heading">Equipaggiamento</h3><span class="support">Quantità</span></div>
        <ul class="lookup-list">
          {#each inventory as item (item.name)}
            <li><button type="button" class="lookup" aria-haspopup="dialog" onclick={() => oninspect(item.name)}>
              <span class="lookup-icon"><Icon name={item.icon} size={19} /></span>
              <span class="lookup-main"><span class="lookup-name">{item.name}</span><small>{item.summary}</small></span>
              <span class="lookup-note quantity">1</span>
              <Icon name="chevron-right" size={15} />
            </button></li>
          {/each}
        </ul>
        <section class="weapon" aria-labelledby="weapon-heading">
          <div class="level-bar"><h3 id="weapon-heading">Armi in uso</h3></div>
          <div class="weapon-title"><Icon name="mastery" size={21} /><h4>Bastone ferrato</h4></div>
          <dl class="metrics weapon-metrics">
            <div><dt>A colpire</dt><dd>+3</dd></div>
            <div><dt>Danno</dt><dd>1d6 contundenti</dd></div>
            <div><dt>Versatile</dt><dd>1d8 a due mani</dd></div>
            <div><dt>Maestria</dt><dd>{multiclass ? 'Abbattere' : 'Non acquisita'}</dd></div>
          </dl>
          <button type="button" class="shell-button" aria-haspopup="dialog" onclick={() => oninspect('Bastone ferrato')}>Dettagli dell’arma</button>
        </section>
      </section>
      <aside class="domain-aside" aria-labelledby="purse-heading">
        <h3 id="purse-heading">Borsa</h3>
        <dl class="recoveries currency">
          <div class="recovery-row"><dt>Platino</dt><dd>0</dd></div>
          <div class="recovery-row"><dt>Oro</dt><dd>38</dd></div>
          <div class="recovery-row"><dt>Electrum</dt><dd>0</dd></div>
          <div class="recovery-row"><dt>Argento</dt><dd>14</dd></div>
          <div class="recovery-row"><dt>Rame</dt><dd>6</dd></div>
        </dl>
      </aside>
    </div>
  </section>
{:else}
  <div class="sheet-domain profile-domain">
    {#if rest}{@render recovery()}{/if}
    <section class="profile" aria-labelledby="profile-heading">
      <div class="section-top"><h2 id="profile-heading">Profilo</h2></div>
      <div class="profile-layout">
        <figure><img src={portrait} alt="Iria Valcorvo, elfa alta con capelli scuri e mantello verde" /></figure>
        <div class="profile-core">
          <h3>{characterName}</h3>
          <p class="support">{classSummary(multiclass)}</p>
          <dl class="recoveries identity">
            <div class="recovery-row"><dt>Specie e lignaggio</dt><dd>Elfa alta</dd></div>
            {#if multiclass}<div class="recovery-row"><dt>Sottoclasse</dt><dd>Circolo della Luna · Druido</dd></div>
              <div class="recovery-row"><dt>Deroga del Dungeon Master</dt><dd>Multiclasse Warlock con Carisma 8</dd></div>{/if}
            <div class="recovery-row"><dt>Livello totale</dt><dd>5</dd></div>
            <div class="recovery-row"><dt>Background</dt><dd>Guida</dd></div>
            <div class="recovery-row"><dt>Lingue</dt><dd>Comune, Elfico, Druidico</dd></div>
            <div class="recovery-row"><dt>Età</dt><dd>92 anni</dd></div>
            <div class="recovery-row"><dt>Aspetto</dt><dd>Capelli neri e mantello verde</dd></div>
            <div class="recovery-row"><dt>Allineamento</dt><dd>Neutrale buono</dd></div>
          </dl>
        </div>
      </div>
    </section>
    <div class="profile-notes">
      <section aria-labelledby="story-heading">
        <h3 id="story-heading">Storia</h3>
        <p class="reading-prose">Iria conosce la via che il fiume seguiva prima della piena. Ogni inverno torna a cercarla sotto il ghiaccio. Conserva le carte che disegnò da apprendista, con il nome dei villaggi cancellati lasciato in fondo al foglio.</p>
      </section>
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
  .sheet-domain { width: min(100%, 70rem); margin-inline: auto; }
  .section-top { padding-block-end: var(--space-3); border-block-end: 1px solid var(--border-strong); }
  .section-top h2 { margin: 0; font: var(--weight-regular) var(--section-size) / var(--section-line-height) var(--heading); }
  .section-top p { overflow-wrap: anywhere; margin: var(--space-1) 0 0; color: var(--muted); font-size: var(--control-size); }
  h3, h4 { margin: 0; font: var(--weight-regular) var(--subsection-size) / var(--subsection-line-height) var(--heading); }
  h4 { font-size: 1.13rem; }
  .domain-columns, .rest-layout, .profile-notes { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, .48fr); gap: clamp(2rem, 5vw, 4.5rem); }
  .domain-main, .domain-aside, .rest-ledger, .rest-options { min-width: 0; }
  .domain-aside { padding-block-start: var(--space-4); }
  .support { color: var(--muted); font-size: var(--control-size); margin-block: var(--space-2) 0; }
  .level-bar { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: var(--space-1) var(--space-3); min-height: 3.2rem; padding-block: var(--space-1); border-block-end: 1px solid var(--border-strong); }
  .level-bar .support { margin: 0; }
  .spell-level, .weapon { margin-block-start: var(--space-3); }
  .spell-level + .spell-level, .weapon { margin-block-start: var(--space-5); }
  .lookup-list { list-style: none; margin: 0; padding: 0; }
  .lookup-list li { border-block-end: 1px solid var(--border); }
  .lookup {
    display: grid;
    grid-template-columns: 2rem minmax(0, 1fr) minmax(0, max-content) auto;
    gap: var(--space-1) var(--space-2);
    align-items: center;
    width: 100%;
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
  .lookup-name { color: var(--ink); font: var(--weight-regular) 1.12rem / 1.2 var(--heading); }
  .lookup small, .lookup-note { font-size: var(--caption-size); }
  .lookup-note { text-align: end; }
  .quantity { color: var(--ink); font-variant-numeric: var(--numeric); }
  .slot-counter {
    --pool-color: var(--magic);
    display: inline-flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-1) var(--space-2);
    min-height: 2.25rem;
    padding: var(--space-1) var(--space-2);
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    color: var(--muted);
    background: var(--surface);
    font: var(--weight-medium) var(--caption-size) / var(--caption-line-height) var(--sans);
  }
  .slot-counter:hover { border-color: var(--magic); color: var(--ink); }
  .source-block, .pact { margin-block-start: var(--space-3); padding: var(--space-3) var(--space-4); border-inline-start: 2px solid var(--magic); background: var(--surface); }
  .pact { margin-block-start: var(--space-5); }
  .pact .slot-counter { background: var(--bg); margin-block-start: var(--space-3); }
  .pact-recovery { display: flex; flex-wrap: wrap; gap: var(--space-1); align-items: center; }
  .metrics { display: flex; flex-wrap: wrap; gap: var(--space-2) var(--space-4); margin: var(--space-2) 0 0; }
  .metrics dt { color: var(--muted); font-size: var(--caption-size); }
  .metrics dd { margin: 0; font-weight: var(--weight-semibold); font-variant-numeric: var(--numeric); }
  .weapon-title { display: flex; align-items: center; gap: var(--space-2); margin-block-start: var(--space-3); }
  .weapon-title :global(svg) { color: var(--accent); }
  .weapon .shell-button { margin-block-start: var(--space-3); }
  .profile-layout { display: grid; grid-template-columns: minmax(0, 14rem) minmax(0, 1fr); gap: clamp(1.25rem, 5vw, 3.75rem); margin-block-start: var(--space-5); }
  .profile-layout figure { margin: 0; }
  .profile-layout img { display: block; width: 100%; height: auto; aspect-ratio: 4 / 5; object-fit: cover; object-position: center 36%; border: 1px solid var(--border-strong); border-radius: var(--radius-panel); }
  .profile-core h3 { overflow-wrap: anywhere; font-size: clamp(1.35rem, 3vw, 2rem); }
  .profile-core .support { margin-block-start: var(--space-1); }
  .profile-core .identity { max-width: 35rem; }
  .profile-notes { margin-block-start: var(--space-6); }
  .profile-notes .reading-prose { margin-block-start: var(--space-2); max-width: 40ch; }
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
  .rest-authority :global(svg) { margin-top: .13rem; }
  @media (max-width: 48rem) {
    .domain-columns, .rest-layout, .profile-notes { grid-template-columns: minmax(0, 1fr); gap: var(--space-5); }
    .domain-aside { padding-block-start: 0; }
  }
  @media (max-width: 36rem) {
    .profile-layout { grid-template-columns: minmax(0, 1fr); gap: var(--space-3); }
    .profile-layout figure { max-width: 9rem; }
    .lookup { grid-template-columns: 1.5rem minmax(0, 1fr) auto; }
    .magic-domain .lookup > :global(svg) { grid-row: 1 / span 2; grid-column: 3; }
    .magic-domain .lookup-note { text-align: start; grid-row: 2; grid-column: 2; }
    .inventory-domain .lookup { grid-template-columns: 1.5rem minmax(0, 1fr) auto auto; }
  }
  @media (pointer: coarse) {
    .slot-counter, .segments button { min-height: var(--control-min); }
  }
</style>
