<script lang="ts">
  import { onMount, tick, untrack } from 'svelte';
  import { damageDraft, damageTypeKeys, damageTypes, hpInteger, maxHitPoints } from '../../src/game/hp-model';
  import type { DamageBasis, DamageDraftPart, DamageType, Defense } from '../../src/game/hp-model';
  import Icon from '../../src/ui/Icon.svelte';

  type Operation = 'damage' | 'heal' | 'temporary';
  type DamagePart = DamageDraftPart & { id: number };

  let { onclose, down = false, hp, temp, onapply }: {
    onclose: () => void;
    down?: boolean;
    hp?: number;
    temp?: number;
    onapply?: (hp: number, temp: number) => void;
  } = $props();

  const uid = $props.id();
  const tabs: { value: Operation; label: string }[] = [
    { value: 'damage', label: 'Danno' },
    { value: 'heal', label: 'Cura' },
    { value: 'temporary', label: 'PF temporanei' },
  ];
  const verbs = { damage: 'Applica danno', heal: 'Applica cura', temporary: 'Assegna PF temporanei' };
  const maximum = 45;
  const initial = untrack(() => ({ current: hp ?? (down ? 0 : 38), temporary: temp ?? (down ? 0 : 5) }));
  const fixtureResistances: (Defense & { kind: 'resistance' })[] = [
    { type: 'fire', kind: 'resistance', applicability: 'always' },
    { type: 'slashing', kind: 'resistance', applicability: 'table' },
  ];

  let dialog: HTMLDialogElement;
  let opener: HTMLElement | null = null;
  let operation = $state<Operation>('damage');
  let basis = $state<DamageBasis>('original');
  let current = $state(initial.current);
  let temporary = $state(initial.temporary);
  let correction = $state(initial.current);
  let healAmount = $state<number | undefined>(6);
  let temporaryAmount = $state<number | undefined>(8);
  let replaceTemporary = $state(false);
  let parts = $state<DamagePart[]>([{ id: 0, type: 'generic', amount: 12 }]);
  let activeId = $state(0);
  let nextId = 1;
  let notice = $state('');
  let override = $state(false);
  let advanced = $state<HTMLDetailsElement>();
  let activePart = $derived(parts.find(part => part.id === activeId));
  let amount = $derived(operation === 'heal' ? healAmount : temporaryAmount);

  let split = $derived(parts.map(part => {
    const original = hpInteger(part.amount) ? part.amount : 0;
    const applicable = basis === 'original'
      ? fixtureResistances.filter(defense => defense.type === 'all' || defense.type === part.type)
      : [];
    const resisted = applicable.some(defense => defense.applicability === 'always');
    const unresolved = !resisted && original > 0 && applicable.some(defense => defense.applicability === 'table');
    const calculated = resisted ? Math.floor(original / 2) : original;
    return { ...part, original, calculated, resisted, unresolved };
  }));
  let damage = $derived(damageDraft(basis, parts, basis === 'original' && override));
  let needsTable = $derived(!override && split.some(part => part.unresolved));
  let damageReady = $derived(damage !== null && !needsTable);
  let finalDamage = $derived(split.reduce((total, part, index) =>
    total + (damage?.overrideFinal?.[index] ?? part.calculated), 0));
  let absorbed = $derived(Math.min(temporary, finalDamage));
  let nextCurrent = $derived(operation === 'damage'
    ? Math.max(0, current - (finalDamage - absorbed))
    : operation === 'heal' ? Math.min(maximum, current + (hpInteger(amount) ? amount : 0)) : current);
  let nextTemporary = $derived(operation === 'damage' ? temporary - absorbed
    : operation === 'temporary' && hpInteger(amount, 1)
      ? (replaceTemporary || temporary === 0 ? amount : temporary) : temporary);
  let ready = $derived(operation === 'damage'
    ? damageReady
    : hpInteger(amount, 1) && (operation !== 'temporary' || nextTemporary !== temporary));

  onMount(() => {
    opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    dialog.showModal();
    focusTab();
  });

  function focusTab() {
    dialog.querySelector<HTMLButtonElement>('[role="tab"][aria-selected="true"]')?.focus({ preventScroll: true });
  }

  function close() {
    onclose();
    if (opener?.isConnected) opener.focus({ preventScroll: true });
  }

  function selectOperation(next: Operation) {
    operation = next;
    notice = '';
    if (advanced) advanced.open = false;
  }

  async function tabKey(event: KeyboardEvent, index: number) {
    const next = {
      ArrowLeft: tabs[(index + tabs.length - 1) % tabs.length].value,
      ArrowRight: tabs[(index + 1) % tabs.length].value,
      Home: tabs[0].value,
      End: tabs[tabs.length - 1].value,
    }[event.key];
    if (!next) return;
    event.preventDefault();
    selectOperation(next);
    await tick();
    focusTab();
  }

  function setAmount(value: number | undefined) {
    if (operation === 'damage' && activePart) activePart.amount = value;
    if (operation === 'heal') healAmount = value;
    if (operation === 'temporary') temporaryAmount = value;
    notice = '';
  }

  function stepAmount(value: number | undefined, delta: number) {
    setAmount(Math.min(maxHitPoints, Math.max(0, (hpInteger(value) ? value : 0) + delta)));
  }

  function typeUsed(type: DamageType) {
    return parts.some(part => part.id !== activeId && part.type === type);
  }

  function setType(type: DamageType) {
    if (!activePart) return;
    activePart.type = type;
    activePart.finalAmount = undefined;
    notice = '';
  }

  function setBasis(value: DamageBasis) {
    basis = value;
    if (value === 'final') override = false;
    notice = '';
  }

  function switchOverride(event: Event & { currentTarget: HTMLInputElement }) {
    if (event.currentTarget.checked) {
      for (const [index, part] of split.entries()) {
        parts[index].finalAmount = part.unresolved ? undefined : part.calculated;
      }
    }
    override = event.currentTarget.checked;
    notice = '';
  }

  function addPart() {
    const nextType = damageTypeKeys.find(type => !parts.some(part => part.type === type));
    if (!nextType) return;
    const id = nextId++;
    parts.push({ id, type: nextType, amount: 0 });
    activeId = id;
    notice = '';
  }

  async function removePart(id: number) {
    const index = parts.findIndex(part => part.id === id);
    parts.splice(index, 1);
    if (activeId === id) activeId = parts[Math.min(index, parts.length - 1)]?.id ?? -1;
    notice = '';
    await tick();
    const remaining = dialog.querySelector<HTMLButtonElement>(`[data-part="${activeId}"]`);
    (remaining ?? dialog.querySelector<HTMLButtonElement>('.add'))?.focus();
  }

  function apply(event: SubmitEvent) {
    event.preventDefault();
    if (!ready) return;
    current = nextCurrent;
    temporary = nextTemporary;
    correction = current;
    if (onapply) {
      onapply(current, temporary);
      dialog.close();
    } else {
      notice = 'Punti ferita aggiornati.';
    }
  }

  function correct() {
    current = correction;
    if (onapply) {
      onapply(current, temporary);
      dialog.close();
    } else {
      notice = 'PF correnti corretti.';
    }
  }
</script>

{#snippet quantity(value: number | undefined)}
  <div class="quantity">
    <label for={uid + '-amount'}>Quantità</label>
    <div class="stepper">
      <button type="button" class="shell-button" aria-label="Diminuisci quantità"
        onclick={() => stepAmount(value, -1)} disabled={!value}>
        <Icon name="minus" size={18} />
      </button>
      <input id={uid + '-amount'} type="number" min="0" max={maxHitPoints} step="1" inputmode="numeric"
        value={value ?? ''} oninput={(event) => {
          const number = event.currentTarget.valueAsNumber;
          setAmount(Number.isNaN(number) ? undefined : number);
        }} />
      <button type="button" class="shell-button" aria-label="Aumenta quantità"
        onclick={() => stepAmount(value, 1)} disabled={value === maxHitPoints}>
        <Icon name="plus" size={18} />
      </button>
    </div>
  </div>
{/snippet}

<dialog class="health-dialog" bind:this={dialog} aria-labelledby={uid + '-title'} onclose={close}>
  <form onsubmit={apply}>
    <header class="dialog-heading">
      <div>
        <h2 id={uid + '-title'}><Icon name="heart" size={24} /> Punti ferita</h2>
        <p><strong>{current} / {maximum} PF</strong>{#if temporary > 0}<span>+{temporary} temporanei</span>{/if}</p>
      </div>
      <button type="button" class="shell-button shell-plain close" aria-label="Chiudi punti ferita"
        onclick={() => dialog.close()}><Icon name="x" size={20} /></button>
    </header>

    <div class="operation-tabs" role="tablist" aria-label="Operazioni sui punti ferita">
      {#each tabs as tab, index (tab.value)}
        <button type="button" role="tab" id={uid + '-tab-' + tab.value}
          aria-selected={operation === tab.value} aria-controls={uid + '-panel-' + tab.value}
          tabindex={operation === tab.value ? 0 : -1}
          onclick={() => selectOperation(tab.value)} onkeydown={(event) => tabKey(event, index)}>{tab.label}</button>
      {/each}
    </div>

    <div class="dialog-body">
      {#each tabs as tab (tab.value)}
        <div class="editor" role="tabpanel" id={uid + '-panel-' + tab.value}
          aria-labelledby={uid + '-tab-' + tab.value} hidden={operation !== tab.value}>
          {#if operation === tab.value}
            {#if tab.value === 'damage'}
              {#if activePart}
                <div class="damage-controls">
                  {@render quantity(activePart.amount)}
                  <fieldset class="basis">
                    <legend>Danno inserito</legend>
                    <div class="segments">
                      <label title="Prima delle difese"><input type="radio" name={uid + '-basis'} value="original" checked={basis === 'original'}
                        onchange={() => setBasis('original')} />Originale</label>
                      <label title="Già calcolato al tavolo"><input type="radio" name={uid + '-basis'} value="final" checked={basis === 'final'}
                        onchange={() => setBasis('final')} />Finale</label>
                    </div>
                  </fieldset>
                  <p class="basis-hint">{basis === 'original'
                    ? 'Originale · Grimoria applica le difese al danno inserito.'
                    : 'Finale · Il danno include già le difese calcolate al tavolo.'}</p>
                </div>

                <fieldset class="types">
                  <legend>Tipo di danno</legend>
                  <div class="type-grid">
                    {#each damageTypeKeys as type (type)}
                      <label title={typeUsed(type) ? damageTypes[type] + ' già presente' : damageTypes[type]}>
                        <input type="radio" name={uid + '-type'} value={type} checked={activePart.type === type}
                          disabled={typeUsed(type)} onchange={() => setType(type)} />
                        <Icon name={`damage-${type}`} size={18} />
                        <span>{damageTypes[type]}</span>
                      </label>
                    {/each}
                  </div>
                </fieldset>
              {/if}

              <div class="parts-section">
                <div class="part-list">
                  {#if parts.length > 1}
                    {#each parts as part (part.id)}
                      <div class="part" class:active={activeId === part.id}>
                        <button type="button" class="part-select" data-part={part.id} aria-pressed={activeId === part.id}
                          onclick={() => activeId = part.id}>
                          <Icon name={`damage-${part.type}`} size={17} />
                          {damageTypes[part.type]} <strong>{part.amount ?? '—'}</strong>
                        </button>
                        <button type="button" class="part-remove" aria-label={`Rimuovi ${damageTypes[part.type]}`}
                          onclick={() => removePart(part.id)}><Icon name="x" size={17} /></button>
                      </div>
                    {/each}
                  {/if}
                  <button type="button" class="shell-button shell-plain add" disabled={parts.length === damageTypeKeys.length}
                    onclick={addPart}><Icon name="plus" size={16} /> Aggiungi componente</button>
                </div>
              </div>
            {:else}
              {@render quantity(amount)}
              {#if tab.value === 'temporary' && temporary > 0}
                <label class="temporary-choice">
                  <input type="checkbox" bind:checked={replaceTemporary} onchange={() => notice = ''} />
                  Sostituisci i {temporary} PF temporanei attuali
                </label>
              {/if}
            {/if}
          {/if}
        </div>
      {/each}

      <div class="outcome">
        <section class="preview" aria-labelledby={uid + '-preview'}>
          <h3 id={uid + '-preview'}>Anteprima</h3>
          <div aria-live="polite" aria-atomic="true">
            {#if operation === 'damage' && !damageReady}
              <p class="hint">{needsTable
                ? 'Il tavolo deve valutare la resistenza al tagliente. Inserisci il danno finale oppure specifica le quantità nelle opzioni del Dungeon Master.'
                : override ? 'Indica quantità originali e finali valide per ogni componente.' : 'Indica una quantità valida per ogni componente.'}</p>
            {:else if operation !== 'damage' && !hpInteger(amount, 1)}
              <p class="hint">Inserisci una quantità intera maggiore di zero.</p>
            {:else}
              {@const before = operation === 'temporary' ? temporary : current}
              {@const after = operation === 'temporary' ? nextTemporary : nextCurrent}
              <div class="forecast">
                <span>{operation === 'temporary' ? 'PF temporanei' : 'PF correnti'}</span>
                <div>
                  {#if before !== after}<span class="previous">{before} → </span>{/if}
                  <strong>{after}</strong>
                  {#if operation !== 'temporary'}<small> / {maximum}</small>{/if}
                </div>
              </div>
              {#if operation === 'damage'}
                <dl class="breakdown">
                  {#each split as part, index (part.id)}
                    {@const result = damage?.overrideFinal?.[index] ?? part.calculated}
                    <div>
                      <dt>{damageTypes[part.type]}
                        {#if override}<small>Valore deciso dal Dungeon Master</small>
                        {:else if part.resisted}<small>Resistenza · metà danno</small>{/if}
                      </dt>
                      <dd>{#if result !== part.original}<span class="previous">{part.original} → </span>{/if}{result}</dd>
                    </div>
                  {/each}
                  {#if split.length > 1}<div class="total"><dt>Danno totale</dt><dd>{finalDamage}</dd></div>{/if}
                  {#if absorbed > 0}<div><dt>Assorbiti dai PF temporanei<small>{temporary} → {nextTemporary} temporanei</small></dt><dd>{absorbed}</dd></div>{/if}
                  {#if finalDamage > temporary + current}<div><dt>Danno eccedente</dt><dd>{finalDamage - temporary - current}</dd></div>{/if}
                </dl>
              {:else if operation === 'heal'}
                <p class="explanation">{nextCurrent - current} PF recuperati{nextCurrent - current < (amount ?? 0) ? ' · raggiunto il massimo' : ''}.</p>
              {:else if temporary > 0}
                <p class="explanation">{replaceTemporary ? 'I nuovi PF temporanei sostituiscono quelli attuali.' : 'Conservi i PF temporanei attuali.'}</p>
              {/if}
            {/if}
          </div>
        </section>

        <details class="advanced" bind:this={advanced}>
          <summary>Opzioni del Dungeon Master</summary>
          <div class="advanced-content">
            {#if operation === 'damage' && basis === 'original'}
              <label class="temporary-choice override">
                <input type="checkbox" checked={override} onchange={switchOverride} /> Decidi i valori finali
              </label>
              {#if override}
                <div class="override-amounts">
                  {#each parts as part (part.id)}
                    <label>
                      {damageTypes[part.type]} finale
                      <input type="number" min="0" max={maxHitPoints} step="1" inputmode="numeric"
                        bind:value={part.finalAmount} oninput={() => notice = ''} />
                    </label>
                  {/each}
                </div>
              {/if}
            {/if}
            <section class="correction" aria-labelledby={uid + '-correction-label'}>
              <h3 id={uid + '-correction-label'}>Correzione diretta</h3>
              <div class="correction-controls">
                <input id={uid + '-correction'} type="range" min="0" max={maximum} step="1" bind:value={correction}
                  aria-label="Correzione PF correnti" aria-valuetext={`${correction} PF`} oninput={() => notice = ''} />
                <output for={uid + '-correction'}>{correction}</output>
              </div>
              <button type="button" class="shell-button shell-plain" disabled={correction === current} onclick={correct}>Correggi PF</button>
            </section>
          </div>
        </details>
      </div>

      <footer>
        <p class:status-empty={!notice} role="status">{notice}</p>
        <div class="footer-actions">
          <button type="button" class="shell-button shell-plain" onclick={() => dialog.close()}>Annulla</button>
          <button type="submit" class="shell-button shell-primary" disabled={!ready}>{verbs[operation]}</button>
        </div>
      </footer>
    </div>
  </form>
</dialog>

<style>
  .health-dialog {
    --safe-top: max(var(--space-2), env(safe-area-inset-top, 0px));
    --safe-right: max(var(--space-2), env(safe-area-inset-right, 0px));
    --safe-bottom: max(var(--space-2), env(safe-area-inset-bottom, 0px));
    --safe-left: max(var(--space-2), env(safe-area-inset-left, 0px));
    --dialog-gutter: var(--space-5);
    box-sizing: border-box;
    inset: var(--safe-top) var(--safe-right) var(--safe-bottom) var(--safe-left);
    inline-size: min(52rem, calc(100% - var(--safe-left) - var(--safe-right)));
    max-inline-size: none;
    max-block-size: calc(100dvh - var(--safe-top) - var(--safe-bottom));
    margin: auto;
    padding: 0;
    overflow: hidden;
    border: 0;
    border-radius: var(--radius-panel);
    background: var(--surface);
    color: var(--ink);
    box-shadow: var(--shadow);
    font: var(--control-size) / var(--control-line-height) var(--sans);
    font-variant-numeric: var(--numeric);
  }

  .health-dialog::backdrop { background: var(--backdrop); }
  form {
    display: flex;
    flex-direction: column;
    max-block-size: calc(100dvh - var(--safe-top) - var(--safe-bottom) - 2px);
    margin: 0;
  }
  .dialog-heading {
    display: flex;
    flex: none;
    align-items: flex-start;
    justify-content: space-between;
    padding: var(--space-4) var(--dialog-gutter) var(--space-3);
    gap: var(--space-3);
  }
  .dialog-heading h2 {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    margin: 0;
    font: var(--section-size) / var(--section-line-height) var(--heading);
  }
  .dialog-heading h2 :global(svg) { color: var(--damage); }
  .dialog-heading p { display: flex; flex-wrap: wrap; gap: 0 var(--space-2); margin: var(--space-1) 0 0; color: var(--muted); font-size: var(--caption-size); }
  .dialog-heading p strong { color: var(--ink); }
  .close { inline-size: var(--control-min); padding: 0; }

  .operation-tabs {
    display: grid;
    flex: none;
    grid-template-columns: repeat(3, minmax(0, max-content));
    gap: var(--space-4);
    padding-inline: var(--dialog-gutter);
    border-block-end: 1px solid var(--border);
  }
  .operation-tabs button {
    min-block-size: var(--control-min);
    margin-block-end: -1px;
    padding: var(--space-1) var(--space-2);
    border: 0;
    border-block-end: 2px solid transparent;
    border-radius: var(--radius-control) var(--radius-control) 0 0;
    background: transparent;
    font: inherit;
    font-weight: var(--weight-semibold);
    color: var(--muted);
    cursor: pointer;
  }
  .operation-tabs button[aria-selected="true"] { border-color: var(--accent); color: var(--ink); }

  .dialog-body {
    display: grid;
    grid-template-columns: minmax(0, 1.6fr) minmax(0, 1fr);
    align-items: start;
    gap: var(--space-3) var(--space-5);
    padding: var(--space-3) var(--dialog-gutter);
    min-block-size: 0;
    overflow: auto;
    overscroll-behavior: contain;
    scroll-padding-block: var(--space-3);
  }
  .editor { min-inline-size: 0; }
  .damage-controls { display: flex; align-items: flex-end; flex-wrap: wrap; gap: var(--space-2) var(--space-5); }
  fieldset { margin: 0; padding: 0; border: 0; min-inline-size: 0; }
  legend, .quantity > label { display: block; padding: 0; margin-block-end: var(--space-2); font-weight: var(--weight-semibold); }

  .stepper {
    display: grid;
    grid-template-columns: var(--control-min) minmax(2.5rem, 4rem) var(--control-min);
    inline-size: max-content;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-control);
    background: var(--bg);
  }
  .stepper > button { border: 0; background: transparent; padding: 0; }
  .stepper > input {
    inline-size: 100%;
    padding: 0;
    border: 0;
    border-inline: 1px solid var(--border);
    border-radius: 0;
    appearance: textfield;
    text-align: center;
    color: var(--ink);
    background: transparent;
    font: var(--weight-semibold) var(--stat-size) / var(--stat-line-height) var(--sans);
    font-variant-numeric: var(--numeric);
  }
  .stepper > input::-webkit-inner-spin-button, .stepper > input::-webkit-outer-spin-button { appearance: none; margin: 0; }

  .segments { display: flex; flex-wrap: wrap; gap: var(--space-1); }
  .segments label, .type-grid label {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: center;
    box-sizing: border-box;
    min-block-size: var(--control-min);
    padding: var(--space-1) var(--space-2);
    border: 0;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--muted);
    cursor: pointer;
  }
  .segments label:hover, .type-grid label:hover { color: var(--ink); }
  .basis-hint { flex-basis: 100%; margin: 0; color: var(--muted); font-size: var(--label-size); }
  .segments input, .type-grid input {
    position: absolute;
    inset: 0;
    inline-size: 100%;
    block-size: 100%;
    margin: 0;
    opacity: 0;
    cursor: inherit;
  }
  .segments label:has(input:checked), .type-grid label:has(input:checked) {
    color: var(--accent);
    font-weight: var(--weight-semibold);
    text-decoration: underline;
    text-underline-offset: .3em;
  }
  .segments label:has(input:focus-visible), .type-grid label:has(input:focus-visible) {
    outline: var(--focus-width) solid var(--focus);
    outline-offset: var(--focus-offset);
  }
  .type-grid label:has(input:disabled) { color: var(--muted); border-color: var(--border); opacity: .7; cursor: default; }
  .hint { margin: var(--space-2) 0 0; color: var(--muted); font-size: var(--caption-size); }

  .types { margin-block-start: var(--space-3); }
  .type-grid { display: grid; grid-template-columns: repeat(5, minmax(0, 1fr)); gap: var(--space-1); }
  .type-grid label { flex-direction: column; gap: 1px; padding: 2px; font-size: var(--caption-size); }
  .type-grid label span { max-inline-size: 100%; overflow-wrap: anywhere; text-align: center; }

  .parts-section, .temporary-choice { margin-block-start: var(--space-2); }
  h3 { margin: 0 0 var(--space-2); font: var(--subsection-size) / var(--subsection-line-height) var(--heading); }
  .part-list { display: flex; flex-wrap: wrap; gap: var(--space-2); align-items: center; }
  .part { display: inline-flex; min-inline-size: 0; }
  .part.active .part-select { text-decoration: underline; text-underline-offset: .3em; }
  .part button {
    display: inline-flex;
    align-items: center;
    min-block-size: var(--control-min);
    gap: var(--space-1);
    border: 0;
    color: var(--ink);
    background: transparent;
    font: inherit;
    cursor: pointer;
  }
  .part-select { padding-inline: var(--space-2); }
  .part-remove { justify-content: center; inline-size: var(--control-min); padding: 0; }
  .part-select strong { color: var(--accent); }
  .add { padding-inline: var(--space-2); }
  .temporary-choice { display: flex; gap: var(--space-2); align-items: center; min-block-size: var(--control-min); }
  .temporary-choice input, .correction input { accent-color: var(--accent); }

  .outcome { display: grid; align-content: start; gap: var(--space-1); min-inline-size: 0; }
  .preview { border-inline-start: 1px solid var(--border); padding-inline-start: var(--space-4); }
  .forecast { padding-block: var(--space-1) var(--space-3); }
  .forecast > span, .forecast small, .previous, .breakdown small, .explanation { color: var(--muted); }
  .forecast > span, .breakdown small { display: block; font-size: var(--label-size); }
  .forecast strong { font-size: var(--stat-size); line-height: 1.2; }
  .forecast .previous { font-size: var(--subsection-size); }
  .breakdown { margin: 0; padding-block-start: var(--space-2); border-block-start: 1px solid var(--border); }
  .breakdown > div { display: flex; justify-content: space-between; align-items: baseline; gap: var(--space-2); padding-block: var(--space-1); }
  .breakdown dd { flex-shrink: 0; margin: 0; font-weight: var(--weight-semibold); }
  .breakdown .previous { margin-inline-end: .2em; font-weight: var(--weight-regular); }
  .total { font-weight: var(--weight-semibold); }
  .explanation { margin: 0; }
  summary { align-content: center; min-block-size: var(--control-min); cursor: pointer; color: var(--accent); }

  .advanced { font-size: var(--label-size); }
  .advanced > summary { color: var(--muted); }
  .advanced-content {
    display: grid;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
  }
  .override { margin: 0; }
  .override-amounts { display: grid; gap: var(--space-2); }
  .override-amounts label { display: grid; grid-template-columns: 1fr minmax(0, 6rem); align-items: center; gap: var(--space-2); }
  .override-amounts input {
    box-sizing: border-box;
    inline-size: 100%;
    min-block-size: var(--control-min);
    padding: var(--space-1);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-control);
    color: var(--ink);
    background: var(--bg);
    font: inherit;
  }
  .correction { padding: var(--space-3) 0 0; border-block-start: 1px solid var(--border); }
  .correction-controls { display: flex; align-items: center; gap: var(--space-2); }
  .correction input { flex: 1; min-inline-size: 0; min-block-size: var(--control-min); margin: 0; }
  .correction output { min-inline-size: 2ch; text-align: end; }
  .correction > button { padding-inline: var(--space-2); }
  footer {
    grid-column: 1 / -1;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2) var(--space-4);
    padding-block-start: var(--space-2);
    border-block-start: 1px solid var(--border);
    background: var(--surface);
  }
  footer p { margin: 0; color: var(--muted); font-size: var(--caption-size); }
  .status-empty { position: absolute; inline-size: 1px; block-size: 1px; overflow: hidden; clip-path: inset(50%); }
  .footer-actions { display: flex; flex-wrap: wrap; gap: var(--space-1); margin-inline-start: auto; }

  @media (max-width: 43rem) {
    .health-dialog { --dialog-gutter: var(--space-3); }
    .dialog-body { grid-template-columns: minmax(0, 1fr); gap: var(--space-2); }
    .operation-tabs { grid-template-columns: repeat(2, minmax(0, .8fr)) minmax(0, 1.4fr); gap: var(--space-1); }
    .operation-tabs button { padding-inline: var(--space-1); }
    .preview { border-inline-start: 0; border-block-start: 1px solid var(--border); padding: var(--space-3) 0 0; }
  }
  @media (max-width: 30rem) {
    .type-grid { grid-template-columns: repeat(auto-fit, minmax(4.75rem, 1fr)); }
    .type-grid label { font-size: .75rem; }
    .damage-controls {
      display: grid;
      grid-template-columns: minmax(0, 8rem) minmax(0, 1fr);
      column-gap: var(--space-2);
    }
    .basis-hint { grid-column: 1 / -1; }
    .damage-controls .stepper { inline-size: auto; }
    .stepper { grid-template-columns: var(--control-min) minmax(0, 2.5rem) var(--control-min); }
    .segments label { padding-inline: var(--space-1); }
  }
</style>
