<script lang="ts">
  import { onMount, tick, untrack } from 'svelte';
  import { damageDraft, damageTypeKeys, damageTypes, hpInteger, maxHitPoints } from '../../src/game/hp-model';
  import type { DamageDraftPart, DamageType, Defense } from '../../src/game/hp-model';
  import Icon, { type IconName } from '../../src/ui/Icon.svelte';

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
  const tabs: { value: Operation; label: string; icon: IconName }[] = [
    { value: 'damage', label: 'Danno', icon: 'damage-generic' },
    { value: 'heal', label: 'Cura', icon: 'heart' },
    { value: 'temporary', label: 'PF Temporanei', icon: 'proficiency' },
  ];
  const verbs = { damage: 'Applica danno', heal: 'Applica cura', temporary: 'Aggiungi PF temporanei' };
  const maximum = 45;
  const initial = untrack(() => ({ current: hp ?? (down ? 0 : 38), temporary: temp ?? (down ? 0 : 5) }));
  const fixtureResistances: (Defense & { kind: 'resistance' })[] = [
    { type: 'fire', kind: 'resistance', applicability: 'always' },
    { type: 'slashing', kind: 'resistance', applicability: 'table' },
  ];

  let dialog: HTMLDialogElement;
  let opener: HTMLElement | null = null;
  let operation = $state<Operation>('damage');
  let current = $state(initial.current);
  let temporary = $state(initial.temporary);
  let healAmount = $state<number>();
  let temporaryAmount = $state<number>();
  let parts = $state<DamagePart[]>([{ id: 0, type: 'generic' }]);
  let activeId = $state(0);
  let nextId = 1;
  let notice = $state('');
  let activePart = $derived(parts.find(part => part.id === activeId));

  let slashingResisted = $state<boolean>();
  let incompleteCount = $derived(parts.filter(part => !hpInteger(part.amount)).length);
  let split = $derived.by(() => {
    const groups = new Map<DamageType, DamagePart[]>();
    for (const part of parts) {
      if (!hpInteger(part.amount)) continue;
      const group = groups.get(part.type);
      if (group) group.push(part);
      else groups.set(part.type, [part]);
    }
    return Array.from(groups, ([type, components]) => {
      const amount = components.reduce((sum, part) => sum + part.amount!, 0);
      const applicable = fixtureResistances.filter(defense => defense.type === 'all' || defense.type === type);
      const conditional = !!amount && applicable.some(defense => defense.applicability === 'table');
      const resisted = applicable.some(defense => defense.applicability === 'always') || (conditional && slashingResisted === true);
      let calculated: number | undefined;
      if (hpInteger(amount) && (!conditional || slashingResisted !== undefined)) {
        calculated = resisted ? Math.floor(amount / 2) : amount;
      }
      return { type, components, amount, resisted, conditional, calculated };
    });
  });
  let needsDecision = $derived(split.some(part => part.conditional));
  let damageReady = $derived(incompleteCount === 0 && damageDraft('original', split, false) !== null && (!needsDecision || slashingResisted !== undefined));
  let finalDamage = $derived(split.reduce((total, part) => total + (part.calculated ?? 0), 0));
  let absorbed = $derived(Math.min(temporary, finalDamage));
  let netDamage = $derived(finalDamage - absorbed);
  let damagedHp = $derived(Math.max(0, current - netDamage));
  let healedHp = $derived(Math.min(maximum, current + (healAmount ?? 0)));
  let grantedTemp = $derived(temporary + (temporaryAmount ?? 0));
  let ready = $derived(operation === 'damage' ? damageReady : operation === 'heal'
    ? hpInteger(healAmount, 1) : hpInteger(temporaryAmount, 1) && hpInteger(grantedTemp));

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
    dialog.querySelector('.dialog-body')?.scrollTo(0, 0);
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

  function enterDigits(text: string) {
    if (text && (!/^\d+$/.test(text) || !hpInteger(Number(text)))) return false;
    setAmount(text ? Number(text) : undefined);
    return true;
  }

  function setType(type: DamageType) {
    if (!activePart) return;
    activePart.type = type;
    notice = '';
  }

  function addPart() {
    const id = nextId++;
    parts.push({ id, type: 'generic' });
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
    if (operation === 'damage') {
      const remainingTemp = temporary - absorbed;
      current = damagedHp;
      temporary = remainingTemp;
    } else if (operation === 'heal') current = healedHp;
    else temporary = grantedTemp;
    if (onapply) {
      onapply(current, temporary);
      dialog.close();
    } else {
      notice = 'Punti ferita aggiornati.';
    }
  }

</script>

{#snippet quantity(value: number | undefined)}
  <fieldset class="quantity">
    <legend>Quantità</legend>
    <div class="keypad">
      <div class="readout">
        <input aria-label="Quantità" type="text" inputmode="none" autocomplete="off" placeholder="0"
          value={value ?? ''} oninput={({ currentTarget }) => {
            if (!enterDigits(currentTarget.value)) currentTarget.value = String(value ?? '');
          }} />
        <button type="button" class="erase" aria-label="Cancella ultima cifra" disabled={value === undefined}
          onclick={() => enterDigits(String(value ?? '').slice(0, -1))}>
          <svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round" aria-hidden="true">
            <path d="M9 5h12v14H9l-7-7zM11 9l6 6m0-6-6 6"/>
          </svg>
        </button>
      </div>
      <div class="digits">
        {#each [1,2,3,4,5,6,7,8,9,0] as digit}
          <button type="button" onclick={() => enterDigits(String(value ?? '') + digit)}
            disabled={!hpInteger(Number(String(value ?? '') + digit))}>{digit}</button>
        {/each}
      </div>
    </div>
  </fieldset>
{/snippet}

<dialog class="health-dialog" bind:this={dialog} aria-label="Punti ferita" onclose={close}>
  <form onsubmit={apply}>
    <header class="dialog-bar">
      <div class="operation-tabs" role="tablist" aria-label="Operazioni sui punti ferita">
        {#each tabs as tab, index (tab.value)}
          <button type="button" role="tab" id={uid + '-tab-' + tab.value}
            aria-selected={operation === tab.value} aria-controls={uid + '-panel-' + tab.value}
            tabindex={operation === tab.value ? 0 : -1}
            onclick={() => selectOperation(tab.value)} onkeydown={(event) => tabKey(event, index)}><Icon name={tab.icon} size={24}/>{tab.label}</button>
        {/each}
      </div>
      <button type="button" class="shell-button shell-plain close" aria-label="Chiudi punti ferita"
        onclick={() => dialog.close()}><Icon name="x" size={24} /></button>
    </header>

    <div class="dialog-body">
      {#each tabs as tab (tab.value)}
        <div class="operation-panel" role="tabpanel" id={uid + '-panel-' + tab.value}
          aria-labelledby={uid + '-tab-' + tab.value} inert={operation !== tab.value} aria-hidden={operation !== tab.value}>
          <div class="editor">
            {#if tab.value === 'damage'}
              {#if activePart}
                {@render quantity(activePart.amount)}

                <fieldset class="types">
                  <legend>Tipo di danno</legend>
                  <div class="type-grid">
                    {#each damageTypeKeys as type (type)}
                      <label>
                        <input type="radio" name={uid + '-type'} value={type} checked={activePart.type === type}
                          onchange={() => setType(type)} />
                        <Icon name={`damage-${type}`} size={30} />
                        <span>{damageTypes[type]}</span>
                      </label>
                    {/each}
                  </div>
                </fieldset>
              {/if}

              <div class="parts-section">
                <div class="part-list">
                  {#if parts.length > 1}
                    {#each parts as part, index (part.id)}
                      <div class="part" class:active={activeId === part.id}>
                        <button type="button" class="part-select" data-part={part.id} aria-pressed={activeId === part.id}
                          onclick={() => activeId = part.id}>
                          <Icon name={`damage-${part.type}`} size={22} />
                          {damageTypes[part.type]} <strong>{part.amount ?? '—'}</strong>
                        </button>
                        <button type="button" class="part-remove" aria-label={`Rimuovi componente ${index + 1}, ${damageTypes[part.type]}`}
                          onclick={() => removePart(part.id)}><Icon name="x" size={22} /></button>
                      </div>
                    {/each}
                  {/if}
                  <button type="button" class="shell-button shell-plain add"
                    onclick={addPart}><Icon name="plus" size={22} /> Aggiungi componente</button>
                </div>
              </div>
            {:else}
              {@render quantity(tab.value === 'heal' ? healAmount : temporaryAmount)}
            {/if}
          </div>

          <section class="preview" aria-label="Resoconto punti ferita">
            <div class="snapshot" aria-label={`${current} punti ferita su ${maximum}, ${temporary} temporanei`}>
              <strong>{current}</strong><span> / {maximum}</span>{#if temporary > 0}<b>+{temporary}</b>{/if}
            </div>
            <div aria-live="polite" aria-atomic="true">
              {#if tab.value === 'damage' && needsDecision}
                <fieldset class="resistance-choice">
                  <legend>Si applica la resistenza al tagliente?</legend>
                  {#each [true, false] as answer}
                    <label><input type="radio" name={uid + '-resistance'} bind:group={slashingResisted} value={answer}/> {answer ? 'Sì' : 'No'}</label>
                  {/each}
                </fieldset>
              {/if}
              {#if tab.value === 'damage' && !split.length}
                <p class="hint">Inserisci una quantità per vedere il danno.</p>
              {:else if tab.value !== 'damage' && !hpInteger(tab.value === 'heal' ? healAmount : temporaryAmount, 1)}
                <p class="hint">Inserisci una quantità intera maggiore di zero.</p>
              {:else if tab.value === 'temporary' && !hpInteger(grantedTemp)}
                <p class="hint">Puoi aggiungere al massimo {maxHitPoints - temporary} PF temporanei.</p>
              {:else}
                {@const before = tab.value === 'temporary' ? temporary : current}
                {@const after = tab.value === 'temporary' ? grantedTemp : tab.value === 'damage' ? damagedHp : healedHp}
                {#if tab.value === 'damage'}
                  <dl class="breakdown">
                    {#each split as part (part.type)}
                      {@const result = part.calculated}
                      <div>
                        <dt>{damageTypes[part.type]}
                          {#if part.components.length > 1}<small>{part.components.map(component => component.amount).join(' + ')}</small>{/if}
                          {#if part.resisted}<small>Resistenza · metà danno</small>{/if}
                        </dt>
                        <dd>{#if result === undefined}{hpInteger(part.amount) ? 'Da valutare' : 'Oltre il limite'}
                          {:else}{#if result !== part.amount}<span class="previous">{part.amount} → </span>{/if}{result}{/if}</dd>
                      </div>
                    {/each}
                    {#if absorbed > 0}<div><dt>Assorbiti dai PF temporanei</dt><dd>−{absorbed}</dd></div>{/if}
                    <div class="total"><dt>{damageReady ? 'Danno netto' : 'Danno netto parziale'}</dt><dd>{netDamage}</dd></div>
                    {#if netDamage > current}<div><dt>Danno eccedente</dt><dd>{netDamage - current}</dd></div>{/if}
                  </dl>
                  {#if incompleteCount}
                    <p class="hint">{incompleteCount === 1 ? '1 componente da completare' : incompleteCount + ' componenti da completare'}</p>
                  {/if}
                {:else if tab.value === 'heal'}
                  <p class="explanation">{healedHp - current} PF recuperati{healedHp - current < (healAmount ?? 0) ? ' · raggiunto il massimo' : ''}.</p>
                {/if}
                <div class="forecast">
                  <span>{tab.value === 'temporary' ? 'PF temporanei' : 'PF'}</span>
                  <span><span class="previous">{before} → </span><strong>{after}</strong></span>
                </div>
              {/if}
            </div>
          </section>
        </div>
      {/each}
    </div>

    <footer>
      <p class:status-empty={!notice} role="status">{notice}</p>
      <div class="footer-actions">
        <button type="button" class="shell-button shell-plain" onclick={() => dialog.close()}>Annulla</button>
        <button type="submit" class="shell-button shell-primary" disabled={!ready}>
          {#each tabs as tab}
            <span class="action-label" class:inactive={tab.value !== operation} aria-hidden={tab.value !== operation}>{verbs[tab.value]}</span>
          {/each}
        </button>
      </div>
    </footer>
  </form>
</dialog>

<style>
  .health-dialog {
    --safe-top: max(var(--space-2), env(safe-area-inset-top, 0px));
    --safe-right: max(var(--space-2), env(safe-area-inset-right, 0px));
    --safe-bottom: max(var(--space-2), env(safe-area-inset-bottom, 0px));
    --safe-left: max(var(--space-2), env(safe-area-inset-left, 0px));
    --dialog-gutter: clamp(1rem, 2.5vw, 2rem);
    --control-size: clamp(1.0625rem, 1rem + .35vw, 1.25rem);
    --label-size: 1rem;
    --caption-size: 1rem;
    --control-min: 3.25rem;
    --stat-size: clamp(2rem, 3vw, 2.5rem);
    --subsection-size: 1.5rem;
    box-sizing: border-box;
    inset: var(--safe-top) var(--safe-right) var(--safe-bottom) var(--safe-left);
    inline-size: min(68rem, calc(100% - var(--safe-left) - var(--safe-right)));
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
  .dialog-bar { display: flex; flex: none; align-items: center; justify-content: space-between; gap: var(--space-1); padding-inline: var(--dialog-gutter); border-block-end: 1px solid var(--border); }
  .health-dialog .shell-button { font-size: var(--control-size); min-block-size: var(--control-min); }
  .close { flex: none; inline-size: var(--control-min); padding: 0; }
  .operation-tabs { display: flex; min-width: 0; gap: var(--space-2); }
  .operation-tabs button {
    display: inline-flex; align-items: center; justify-content: center; gap: var(--space-1);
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
    padding: var(--space-5) var(--dialog-gutter);
    min-block-size: 0;
    overflow: auto;
    overscroll-behavior: contain;
  }
  /* Every panel contributes its intrinsic height to the same grid cell. */
  .operation-panel {
    grid-area: 1 / 1;
    display: grid;
    grid-template-columns: minmax(0, 1.6fr) minmax(0, 1fr);
    gap: var(--space-3) var(--space-5);
    align-content: start;
    align-items: start;
  }
  .operation-panel[inert] { visibility: hidden; }
  .editor { min-inline-size: 0; }
  fieldset { margin: 0; padding: 0; border: 0; min-inline-size: 0; }
  legend { padding: 0; margin-block-end: var(--space-2); font-weight: var(--weight-semibold); }
  .keypad { display: flex; align-items: center; flex-wrap: wrap; gap: var(--space-2) var(--space-4); }
  .readout { display: flex; align-items: center; border-block-end: 1px solid var(--accent); }
  .readout input {
    width: 5.5ch; padding: var(--space-1) 0; border: 0; background: transparent; color: var(--ink);
    font: var(--weight-semibold) 2rem/1.2 var(--sans); font-variant-numeric: tabular-nums;
  }
  .digits { display: grid; grid-template-columns: repeat(5, minmax(var(--control-min), 1fr)); gap: var(--space-1); }
  .keypad button {
    display: grid; place-items: center; min-width: var(--control-min); min-height: var(--control-min); padding: 0;
    border: 0; border-radius: var(--radius-control); color: var(--ink); background: transparent;
    font: var(--weight-medium) 1.375rem/1 var(--sans); touch-action: manipulation; cursor: pointer;
  }
  .digits button { background: color-mix(in srgb, var(--accent) 8%, transparent); }
  .keypad button:enabled:hover, .keypad button:active { color: var(--accent); background: var(--raised); }
  .keypad button:disabled { opacity: .4; }
  .type-grid label {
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
  .type-grid label:hover { color: var(--ink); }
  .type-grid input {
    position: absolute;
    inset: 0;
    inline-size: 100%;
    block-size: 100%;
    margin: 0;
    opacity: 0;
    cursor: inherit;
  }
  .type-grid label:has(input:checked) {
    color: var(--accent);
    font-weight: var(--weight-semibold);
    text-decoration: underline;
    text-underline-offset: .3em;
  }
  .type-grid label:has(input:focus-visible) {
    outline: var(--focus-width) solid var(--focus);
    outline-offset: var(--focus-offset);
  }
  .hint { margin: var(--space-2) 0 0; color: var(--muted); font-size: var(--caption-size); }

  .types { margin-block-start: var(--space-5); }
  .type-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 6.5rem), 1fr)); gap: var(--space-2) var(--space-1); }
  .type-grid label { flex-direction: column; gap: var(--space-1); padding: var(--space-1); font-size: var(--label-size); }
  .type-grid label span { max-inline-size: 100%; overflow-wrap: anywhere; text-align: center; }

  .parts-section { margin-block-start: var(--space-2); }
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
  .preview { border-inline-start: 1px solid var(--border); padding-inline-start: var(--space-4); }
  .snapshot { display: flex; gap: var(--space-1); align-items: baseline; margin-bottom: var(--space-3); font-size: var(--subsection-size); }
  .snapshot strong, .forecast strong { font-size: var(--stat-size); line-height: 1.2; }
  .snapshot b { color: var(--accent); margin-inline-start: var(--space-1); font-size: var(--control-size); }
  .snapshot span, .previous, .breakdown small, .explanation { color: var(--muted); }
  .breakdown small { display: block; font-size: var(--label-size); }
  .forecast { display: flex; justify-content: space-between; align-items: baseline; gap: var(--space-2); border-top: 1px solid var(--border); margin-top: var(--space-2); padding-top: var(--space-2); }
  .breakdown { margin: 0; padding-block-start: var(--space-2); border-block-start: 1px solid var(--border); }
  .breakdown > div { display: flex; justify-content: space-between; align-items: baseline; gap: var(--space-2); padding-block: var(--space-1); }
  .breakdown dd { flex-shrink: 0; margin: 0; font-weight: var(--weight-semibold); }
  .breakdown .previous { margin-inline-end: .2em; font-weight: var(--weight-regular); }
  .total { font-weight: var(--weight-semibold); }
  .explanation { margin: 0; }
  .resistance-choice label { display: inline-flex; align-items: center; gap: var(--space-1); min-height: var(--control-min); margin-inline-end: var(--space-3); }
  footer {
    flex: none;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2) var(--space-4);
    padding: var(--space-2) var(--dialog-gutter);
    border-block-start: 1px solid var(--border);
    background: var(--surface);
  }
  footer p { margin: 0; color: var(--muted); font-size: var(--caption-size); }
  .status-empty { position: absolute; inline-size: 1px; block-size: 1px; overflow: hidden; clip-path: inset(50%); }
  .footer-actions button[type="submit"] { display: grid; place-items: center; }
  .action-label { grid-area: 1 / 1; }
  .action-label.inactive { visibility: hidden; }
  .footer-actions { display: flex; flex-wrap: wrap; gap: var(--space-1); margin-inline-start: auto; }

  @media (max-width: 43rem) {
    .health-dialog { --dialog-gutter: var(--space-3); }
    .operation-panel { grid-template-columns: minmax(0, 1fr); gap: var(--space-2); }
    .operation-tabs { gap: 0; }
    .operation-tabs button { padding-inline: var(--space-1); }
    .preview { border-inline-start: 0; border-block-start: 1px solid var(--border); padding: var(--space-3) 0 0; }
  }
  @media (max-width: 30rem) {
    .health-dialog { --control-min: 3rem; }
    .keypad { display: grid; }
    .readout { justify-self: start; }
    .dialog-bar { padding-inline: var(--space-1); }
    .operation-tabs { flex: 1; }
    .operation-tabs button { flex: 1 1 auto; flex-direction: column; gap: 2px; font-size: 1rem; }
    .footer-actions { display: grid; width: 100%; grid-template-columns: auto minmax(0, 1fr); }

  }
</style>
