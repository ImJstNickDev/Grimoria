<script lang="ts">
  import { onMount, tick, untrack } from 'svelte';
  import { damageTypeKeys, damageTypes, hpInteger, maxHitPoints } from '../../src/game/hp-model';
  import type { DamageBasis, DamageType } from '../../src/game/hp-model';
  import Icon from '../../src/ui/Icon.svelte';

  type Operation = 'damage' | 'heal' | 'temporary';
  type DamagePart = { id: number; type: DamageType; amount: number | undefined };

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
  const fixtureResistance = 'fire';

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
  let parts = $state<DamagePart[]>([{ id: 0, type: 'fire', amount: 12 }]);
  let activeId = $state(0);
  let nextId = 1;
  let notice = $state('');
  let activePart = $derived(parts.find(part => part.id === activeId));
  let amount = $derived(operation === 'heal' ? healAmount : temporaryAmount);

  let split = $derived(parts.map(part => {
    const original = hpInteger(part.amount) ? part.amount : 0;
    const resisted = basis === 'original' && part.type === fixtureResistance;
    return { ...part, original, resisted, final: resisted ? Math.floor(original / 2) : original };
  }));
  let finalDamage = $derived(split.reduce((total, part) => total + part.final, 0));
  let absorbed = $derived(Math.min(temporary, finalDamage));
  let nextCurrent = $derived(operation === 'damage'
    ? Math.max(0, current - (finalDamage - absorbed))
    : operation === 'heal' ? Math.min(maximum, current + (hpInteger(amount) ? amount : 0)) : current);
  let nextTemporary = $derived(operation === 'damage' ? temporary - absorbed
    : operation === 'temporary' && hpInteger(amount, 1)
      ? (replaceTemporary || temporary === 0 ? amount : temporary) : temporary);
  let ready = $derived(operation === 'damage'
    ? parts.length > 0 && parts.every(part => hpInteger(part.amount))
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

  async function addPart() {
    const nextType = damageTypeKeys.find(type => !parts.some(part => part.type === type));
    if (!nextType) return;
    const id = nextId++;
    parts.push({ id, type: nextType, amount: 0 });
    activeId = id;
    notice = '';
    await tick();
    document.getElementById(uid + '-amount')?.focus();
  }

  async function removePart(id: number) {
    const index = parts.findIndex(part => part.id === id);
    parts.splice(index, 1);
    if (activeId === id) activeId = parts[Math.min(index, parts.length - 1)]?.id ?? -1;
    notice = '';
    await tick();
    dialog.querySelector<HTMLButtonElement>(`[data-part="${activeId}"]`)?.focus();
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
      notice = 'Simulazione applicata. Valori aggiornati in questa finestra.';
    }
  }

  function showPreview() {
    const preview = document.getElementById(uid + '-preview');
    preview?.scrollIntoView({ block: 'start' });
    preview?.focus({ preventScroll: true });
  }

  function correct() {
    current = correction;
    onapply?.(current, temporary);
    notice = 'Correzione simulata dei PF correnti.';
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
        <p><strong>{current} / {maximum} PF</strong><span>+{temporary} temporanei</span></p>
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
                    <legend>Valore inserito</legend>
                    <div class="segments">
                      <label><input type="radio" name={uid + '-basis'} value="original" bind:group={basis} onchange={() => notice = ''} />Originale</label>
                      <label><input type="radio" name={uid + '-basis'} value="final" bind:group={basis} onchange={() => notice = ''} />Finale</label>
                    </div>
                  </fieldset>
                </div>
                <p class="hint">{basis === 'original' ? 'Prima delle difese del personaggio.' : 'Già calcolato al tavolo.'}</p>

                <fieldset class="types">
                  <legend>Tipo di danno</legend>
                  <div class="type-grid">
                    {#each damageTypeKeys as type (type)}
                      <label title={typeUsed(type) ? damageTypes[type] + ' già presente' : damageTypes[type]}>
                        <input type="radio" name={uid + '-type'} value={type} checked={activePart.type === type}
                          disabled={typeUsed(type)} onchange={() => {
                            if (activePart) activePart.type = type;
                            notice = '';
                          }} />
                        <Icon name={`damage-${type}`} size={20} />
                        <span>{damageTypes[type]}</span>
                      </label>
                    {/each}
                  </div>
                </fieldset>
              {/if}

              <div class="parts-section">
                <h3>Componenti</h3>
                <div class="part-list">
                  {#each parts as part (part.id)}
                    <div class="part" class:active={activeId === part.id}>
                      <button type="button" class="part-select" data-part={part.id} aria-pressed={activeId === part.id}
                        onclick={() => activeId = part.id}>
                        <Icon name={`damage-${part.type}`} size={17} />
                        {damageTypes[part.type]} <strong>{part.amount ?? '—'}</strong>
                      </button>
                      <button type="button" class="part-remove" disabled={parts.length === 1}
                        aria-label={`Rimuovi ${damageTypes[part.type]}`} onclick={() => removePart(part.id)}>
                        <Icon name="x" size={17} />
                      </button>
                    </div>
                  {/each}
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

      <aside class="outcome" aria-label="Esito e correzione">
        <section class="preview" aria-labelledby={uid + '-preview'}>
          <h3 id={uid + '-preview'} tabindex="-1">Anteprima</h3>
          <div class="preview-current">
            <span>PF correnti</span>
            <strong>{current} → {nextCurrent}</strong>
          </div>
          <dl class="preview-data">
            {#if operation === 'damage'}
              <div><dt>Danno finale</dt><dd>{finalDamage}</dd></div>
              <div><dt>Assorbiti dai temporanei</dt><dd>{absorbed}</dd></div>
            {:else if operation === 'heal'}
              <div><dt>PF recuperati</dt><dd>{nextCurrent - current}</dd></div>
            {/if}
            <div><dt>PF temporanei</dt><dd>{temporary} → {nextTemporary}</dd></div>
          </dl>

          {#if operation === 'damage'}
            {#if basis === 'original'}<p class="hint fixture-note">Resistenza al fuoco di esempio.</p>{/if}
            <details>
              <summary>Dettagli del calcolo</summary>
              <ul>
                {#each split as part (part.id)}
                  <li>
                    <span>{damageTypes[part.type]}{#if part.resisted}<small>Resistenza di esempio</small>{/if}</span>
                    <strong>{basis === 'original' ? `${part.original} → ` : ''}{part.final}</strong>
                  </li>
                {/each}
              </ul>
              {#if finalDamage > temporary + current}
                <p class="hint">Danno eccedente {finalDamage - temporary - current}.</p>
              {/if}
            </details>
          {/if}
        </section>

        <section class="correction" aria-labelledby={uid + '-correction-label'}>
          <h3 id={uid + '-correction-label'}>Correzione diretta</h3>
          <div class="correction-controls">
            <input id={uid + '-correction'} type="range" min="0" max={maximum} step="1" bind:value={correction}
              aria-label="Correzione PF correnti" aria-valuetext={`${correction} PF`} oninput={() => notice = ''} />
            <output for={uid + '-correction'}>{correction}</output>
          </div>
          <button type="button" class="shell-button shell-plain" disabled={correction === current} onclick={correct}>Correggi PF</button>
        </section>
      </aside>
    </div>

    <footer>
      <p class:status-note={!notice} role="status">{notice || 'Simulazione locale.'}</p>
      {#if !notice}
        <button type="button" class="shell-button shell-plain jump" onclick={showPreview}>
          <span>Anteprima PF</span><strong>{current} → {nextCurrent}</strong>
        </button>
      {/if}
      <button type="submit" class="shell-button shell-primary" disabled={!ready}>{verbs[operation]}</button>
    </footer>
  </form>
</dialog>

<style>
  .health-dialog {
    --safe-top: max(var(--space-2), env(safe-area-inset-top, 0px));
    --safe-right: max(var(--space-2), env(safe-area-inset-right, 0px));
    --safe-bottom: max(var(--space-2), env(safe-area-inset-bottom, 0px));
    --safe-left: max(var(--space-2), env(safe-area-inset-left, 0px));
    --dialog-gutter: var(--space-5);
    --damage-type-width: 5.375rem;
    box-sizing: border-box;
    inset: var(--safe-top) var(--safe-right) var(--safe-bottom) var(--safe-left);
    inline-size: min(52rem, calc(100% - var(--safe-left) - var(--safe-right)));
    max-inline-size: none;
    max-block-size: calc(100dvh - var(--safe-top) - var(--safe-bottom));
    margin: auto;
    padding: 0;
    overflow: hidden;
    border: 1px solid var(--border-strong);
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
    grid-template-columns: minmax(0, 1.65fr) minmax(0, 1fr);
    gap: var(--space-5);
    padding: var(--space-4) var(--dialog-gutter);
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
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-control);
    background: var(--bg);
    color: var(--ink);
    cursor: pointer;
  }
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
    color: var(--on-selection);
    background: var(--selection);
    border-color: var(--selection);
  }
  .segments label:has(input:focus-visible), .type-grid label:has(input:focus-visible) {
    outline: var(--focus-width) solid var(--focus);
    outline-offset: var(--focus-offset);
  }
  .type-grid label:has(input:disabled) { color: var(--muted); border-color: var(--border); opacity: .7; cursor: default; }
  .hint { margin: var(--space-2) 0 0; color: var(--muted); font-size: var(--caption-size); }

  .types { margin-block-start: var(--space-4); }
  .type-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, var(--damage-type-width)), 1fr)); gap: var(--space-2); }
  .type-grid label { flex-direction: column; min-block-size: 3.375rem; gap: var(--space-1); padding-inline: 2px; font-size: var(--caption-size); }
  .type-grid label span { text-align: center; }

  .parts-section, .temporary-choice { margin-block-start: var(--space-4); }
  h3 { margin: 0 0 var(--space-2); font: var(--subsection-size) / var(--subsection-line-height) var(--heading); }
  .part-list { display: flex; flex-wrap: wrap; gap: var(--space-2); align-items: center; }
  .part { display: inline-flex; min-inline-size: 0; border: 1px solid var(--border); border-radius: var(--radius-control); }
  .part.active { background: var(--raised); border-color: var(--border-strong); }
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
  .part-remove:disabled { display: none; }
  .part-select strong { color: var(--accent); }
  .add { padding-inline: var(--space-2); }
  .temporary-choice { display: flex; gap: var(--space-2); align-items: center; min-block-size: var(--control-min); }
  .temporary-choice input, .correction input { accent-color: var(--accent); }

  .outcome { display: grid; align-content: start; gap: var(--space-4); min-inline-size: 0; }
  .preview {
    padding: var(--space-3);
    border: 1px solid var(--border);
    border-radius: var(--radius-panel);
    background: var(--bg);
  }
  .preview h3 { scroll-margin-block-start: var(--space-2); }
  .preview-current {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    align-items: baseline;
    gap: var(--space-1) var(--space-2);
    padding-block: var(--space-2);
    border-block: 1px solid var(--border);
  }
  .preview-current strong { color: var(--accent); font-size: var(--stat-size); }
  .preview-data { display: grid; gap: var(--space-1); margin: var(--space-2) 0 0; }
  .preview-data > div, .preview li { display: flex; align-items: baseline; justify-content: space-between; gap: var(--space-2); }
  dt, .preview small { color: var(--muted); }
  dd { margin: 0; font-weight: var(--weight-semibold); white-space: nowrap; }
  details { margin-block-start: var(--space-2); border-block-start: 1px solid var(--border); }
  summary { align-content: center; min-block-size: var(--control-min); cursor: pointer; color: var(--accent); }
  .preview ul { display: grid; gap: var(--space-2); list-style: none; margin: 0; padding: 0; }
  .preview small { display: block; font-size: var(--caption-size); }
  .preview li strong { white-space: nowrap; }

  .correction { padding: var(--space-3) 0 0; border-block-start: 1px solid var(--border); }
  .correction-controls { display: flex; align-items: center; gap: var(--space-2); }
  .correction input { flex: 1; min-inline-size: 0; min-block-size: var(--control-min); margin: 0; }
  .correction output { min-inline-size: 2ch; text-align: end; }
  .correction > button { padding-inline: var(--space-2); }
  footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2) var(--space-4);
    padding: var(--space-3) var(--dialog-gutter);
    border-block-start: 1px solid var(--border);
    background: var(--surface);
  }
  footer p { margin: 0; color: var(--muted); font-size: var(--caption-size); }
  footer button { flex: none; }
  footer .jump { display: none; }
  .fixture-note { font-size: var(--caption-size); }

  @media (max-width: 43rem) {
    .health-dialog { --dialog-gutter: var(--space-3); --damage-type-width: 5.5rem; }
    .dialog-body { grid-template-columns: minmax(0, 1fr); gap: var(--space-5); }
    .operation-tabs { grid-template-columns: repeat(3, minmax(0, 1fr)); gap: var(--space-1); }
    .operation-tabs button { padding-inline: var(--space-1); }
    footer .status-note { display: none; }
    footer .jump { display: inline-flex; gap: var(--space-2); padding-inline: var(--space-2); }
    .jump span { color: var(--muted); font-weight: var(--weight-medium); }
  }
  @media (max-width: 24rem) {
    .damage-controls { column-gap: var(--space-2); }
    .stepper { grid-template-columns: var(--control-min) 2.5rem var(--control-min); }
    .segments label { padding-inline: var(--space-1); }
    footer { display: grid; grid-template-columns: minmax(0, 1fr); gap: var(--space-1); padding-block-start: var(--space-1); }
    footer button { inline-size: 100%; }
    footer .jump { justify-content: space-between; }
  }
</style>
