<script lang="ts">
  import { tick } from 'svelte';
  import { SvelteSet } from 'svelte/reactivity';
  import { coinTotal, formatCoins, formatCopper } from '../../catalog/money';
  import { catalogName, referenceKey } from '../api';
  import type { ChoiceBenefit, ChoiceOption, ChoiceView, Coin, EntryRef, ShopSource } from '../api';
  import { diagnosticLabel } from '../labels';
  import type { StepProps } from '../step-types';
  import { equipmentChoiceSummaryStatus, equipmentSelectionStatus } from './equipment';

  let {choices, sources, input, options, evaluation, disabled, pending, onChange}: Pick<StepProps,
    'input' | 'options' | 'evaluation' | 'disabled' | 'pending' | 'onChange'
  > & {choices: ChoiceView[]; sources: ShopSource[]} = $props();

  const uid = $props.id();
  const collapsedSources = new SvelteSet<string>();

  type Source = {ref: EntryRef; name?: string; choices: ChoiceView[]; received?: ShopSource};
  type ChoiceStatus = ReturnType<typeof equipmentChoiceSummaryStatus>;

  const groups = $derived.by(() => {
    const groups = new Map<string, Source>();
    const choiceIds = new Set(choices.map(choice => choice.id));
    const ensureGroup = (ref: EntryRef) => {
      const key = referenceKey(ref);
      const group = groups.get(key) ?? {ref, choices: []};
      groups.set(key, group);
      return group;
    };
    for (const choice of choices) {
      if (!choice.parentChoiceId || !choiceIds.has(choice.parentChoiceId)) {
        const group = ensureGroup(choice.source);
        group.choices.push(choice);
        group.name ??= choice.sourceName;
      }
    }
    for (const source of sources) ensureGroup(source.source).received = source;
    const preferred = [input.classes?.[0], input.background].flatMap(ref => ref ? [referenceKey(ref)] : []);
    const order = (key: string) => preferred.includes(key) ? preferred.indexOf(key) : preferred.length;
    return [...groups].sort(([a], [b]) => order(a) - order(b)).map(([, group]) => group);
  });

  function components(choice: ChoiceView, optionId: string) {
    return choices.filter(child => child.parentChoiceId === choice.id && child.parentOptionId === optionId);
  }

  function selectedComponents(choice: ChoiceView) {
    return [...new Set(input.choices[choice.id] ?? [])].flatMap(id => components(choice, id));
  }

  function update(choice: ChoiceView, ids: string[]) {
    if (pending || disabled) return;
    const next = {...input.choices, [choice.id]: ids};
    function prune(parent: ChoiceView, kept: readonly string[]) {
      for (const child of choices) {
        if (child.parentChoiceId !== parent.id || (child.parentOptionId && kept.includes(child.parentOptionId))) continue;
        delete next[child.id];
        prune(child, []);
      }
    }
    prune(choice, ids);
    onChange({...input, choices: next});
  }

  function toggle(choice: ChoiceView, option: ChoiceOption, checked: boolean) {
    const selected = input.choices[choice.id] ?? [];
    if (!checked) return update(choice, selected.filter(value => value !== option.id));
    if (!option.available || selected.includes(option.id)) return;
    if (choice.max === 1) update(choice, [option.id]);
    else if (selected.length < choice.max) update(choice, [...selected, option.id]);
  }

  function branch(option: ChoiceOption) {
    const coins: Partial<Record<Coin, number>> = {};
    const items: ChoiceBenefit[] = [];
    const notes: string[] = [];
    for (const benefit of option.benefits ?? []) {
      if (benefit.coin) {
        coins[benefit.coin] = (coins[benefit.coin] ?? 0) + (benefit.quantity ?? 1);
      } else if (benefit.kind === 'entry' && benefit.entry) {
        items.push(benefit);
      } else if (benefit.kind === 'rule' && benefit.description) {
        notes.push(benefit.description);
      }
    }
    const funds = coinTotal(coins);
    return {option, coins, funds, items, notes,
      moneyOnly: funds > 0 && !items.length && !notes.length && !option.pendingChoices?.length};
  }

  function cards(choice: ChoiceView) {
    const rows = choice.options.map(branch);
    const kit = !choice.parentChoiceId && (
      /(?:^|\/)starting-equipment(?:-\d+)?$/.test(choice.id)
      || rows.some(row => row.funds || row.notes.length || row.option.pendingChoices?.length || row.items.length > 1)
    );
    let alternatives = 0;
    return rows.map(row => {
      if (!kit) return {...row, title: row.option.name, kit};
      const index = row.moneyOnly ? 0 : alternatives++;
      const title = row.option.label ?? (row.moneyOnly ? 'Solo monete'
        : index === 0 ? 'Dotazione' : index === 1 ? 'Dotazione alternativa' : `Dotazione alternativa ${index}`);
      return {...row, title, kit};
    });
  }

  function choiceStatuses(choice: ChoiceView): ChoiceStatus[] {
    const selected = input.choices[choice.id] ?? [];
    const statuses: ChoiceStatus[] = [equipmentChoiceSummaryStatus(choice, selected, evaluation?.retainedChoices[choice.id] ?? [], pending)];
    if (choice.options.some(option => selected.includes(option.id) && option.pendingChoices?.length && !components(choice, option.id).length)) {
      statuses.push('incomplete');
    }
    return [...statuses, ...selectedComponents(choice).flatMap(choiceStatuses)];
  }

  function summaryFor(group: Source) {
    const titles = group.choices.flatMap(choice => {
      const selected = input.choices[choice.id] ?? [];
      return cards(choice).filter(({option}) => selected.includes(option.id)).map(({title}) => title);
    });
    const statuses = group.choices.flatMap(choiceStatuses);
    const title = titles.join(' · ') || (group.received ? 'Dotazione ricevuta' : 'Nessuna scelta');
    const status = statuses.includes('review') ? 'Da rivedere'
      : statuses.includes('incomplete') && (titles.length || group.received) ? 'Da completare'
      : statuses.includes('pending') ? 'In verifica' : undefined;
    return {title, status};
  }

  function preserveFocus(panel: HTMLElement, collapsed: () => boolean) {
    $effect.pre(() => {
      if (!collapsed() || !panel.contains(document.activeElement)) return;
      const source = panel.closest('.kit-source');
      void tick().then(() => {
        if (collapsed()) source?.querySelector<HTMLButtonElement>('.kit-toggle')?.focus();
      });
    });
  }

  const selectedNotes = $derived(new Set(choices.flatMap(choice => choice.options
    .filter(option => (input.choices[choice.id] ?? []).includes(option.id))
    .flatMap(option => branch(option).notes))));
</script>

{#snippet itemLines(items: ChoiceBenefit[])}
  <ul class="kit-items">
    {#each items as item}
      <li>{item.quantity ?? 1} × {item.name ?? (item.entry ? catalogName(item.entry, options) : '')}</li>
    {/each}
  </ul>
{/snippet}

{#snippet pendingComponents(option: ChoiceOption)}
  <ul class="kit-items campaign-muted">
    {#each option.pendingChoices as component}
      <li>{component.label} · {component.min === component.max ? component.max : `${component.min}–${component.max}`} da scegliere</li>
    {/each}
  </ul>
{/snippet}

{#snippet choiceGroup(choice: ChoiceView, hasReceived: boolean)}
  {@const selected = input.choices[choice.id] ?? []}
  {@const retained = evaluation?.retainedChoices[choice.id] ?? []}
  {@const missing = selected.filter(id => !choice.options.some(option => option.id === id))}
  {#if choice.equipmentNote}
    <p class="kit-note">{choice.equipmentNote}</p>
  {/if}
  {#if choice.options.length || missing.length || !choice.equipmentNote}
    <fieldset class="kit-group" {disabled} aria-busy={pending}>
      <legend>{choice.label}</legend>
      {#if !choice.options.length && !choice.equipmentNote}
        <p class="campaign-muted">Nessuna alternativa disponibile nella campagna.</p>
      {:else if choice.min !== 1 || choice.max !== 1}
        <p class="campaign-muted">{retained.length} selezionate · da {choice.min} a {choice.max}</p>
      {/if}
      <div class="kit-variants">
        {#each cards(choice) as {option, title, kit, items, coins, funds, notes} (option.id)}
          {@const checked = selected.includes(option.id)}
          {@const status = equipmentSelectionStatus(option.id, retained, pending)}
          {@const accepted = checked && status === 'active'}
          {@const children = checked ? components(choice, option.id) : []}
          {@const showItems = kit ? items : items.filter(item => item.quantity !== 1 || item.name !== title)}
          <div class="kit-option" class:current={checked}>
            <label>
              <input type={choice.min === 1 && choice.max === 1 ? 'radio' : 'checkbox'}
                name={uid + '-' + choice.id} {checked} aria-disabled={pending || undefined}
                disabled={!checked && (!option.available || (choice.max !== 1 && selected.length >= choice.max))}
                onclick={(event) => {if (pending) event.preventDefault();}}
                onkeydown={(event) => {
                  if (pending && [' ', 'ArrowDown', 'ArrowUp', 'ArrowLeft', 'ArrowRight'].includes(event.key)) event.preventDefault();
                }}
                onchange={(event) => toggle(choice, option, event.currentTarget.checked)} />
              <strong>{title}</strong>
            </label>
            {#if checked}
              <small class:campaign-muted={status !== 'review'} class:campaign-problem={status === 'review'}>
                {status === 'active' ? 'Scelta attiva' : status === 'selected' ? 'Selezionata' : 'Da rivedere'}
              </small>
            {/if}
            {#if funds}
              <p class="kit-funds">{formatCopper(funds)}</p>
              {#if formatCoins(coins) !== formatCopper(funds)}
                <small class="campaign-muted">{accepted ? 'Monete ricevute' : 'Tagli previsti'}: {formatCoins(coins)}</small>
              {/if}
            {/if}
            {#if showItems.length}
              {@render itemLines(showItems.slice(0, 3))}
              {#if showItems.length > 3 && (!accepted || !hasReceived)}
                <details>
                  <summary>Altri {showItems.length - 3} oggetti</summary>
                  {@render itemLines(showItems.slice(3))}
                </details>
              {/if}
            {/if}
            {#if !children.length && option.pendingChoices?.length}
              {@render pendingComponents(option)}
            {/if}
            {#each notes as note}
              <p class="kit-note">{note}</p>
            {/each}
            {#if !option.available && option.issues.length}
              <small class="campaign-problem">{[...new Set(option.issues.map(diagnosticLabel))].join(' · ')}</small>
            {/if}
          </div>
        {/each}
      </div>
      {#if missing.length}
        <p class="campaign-problem">Una scelta precedente richiede una nuova selezione.</p>
        <button type="button" aria-disabled={pending || undefined} onclick={() => update(choice, selected.filter(id => !missing.includes(id)))}>
          Rimuovi scelte non disponibili
        </button>
      {/if}
    </fieldset>
  {/if}
{/snippet}

{#snippet choiceComponents(choice: ChoiceView, hasReceived: boolean)}
  {#each selectedComponents(choice) as child (child.id)}
    <div class="kit-component">
      {@render choiceGroup(child, hasReceived)}
      {@render choiceComponents(child, hasReceived)}
    </div>
  {/each}
{/snippet}

{#snippet grantDetails(received: ShopSource)}
  {@const denominations = formatCoins(received.coins)}
  {@const copper = received.copper === undefined ? coinTotal(received.coins) : received.copper}
  {#if denominations}
    {#if copper != null}<p class="kit-funds">{formatCopper(copper)}</p>{/if}
    {#if copper == null || denominations !== formatCopper(copper)}
      <p class="campaign-muted">Monete ricevute: {denominations}</p>
    {/if}
  {/if}
  {#if received.items.length}
    <ul class="kit-items">
      {#each received.items as item (referenceKey(item.entry))}
        <li>{item.quantity} × {item.name}</li>
      {/each}
    </ul>
  {/if}
{/snippet}

{#each groups as group, index (referenceKey(group.ref))}
  {@const key = referenceKey(group.ref)}
  {@const id = `${uid}-source-${index}`}
  {@const collapsed = collapsedSources.has(key)}
  <section class="builder-card kit-source" aria-labelledby={id}>
    <div class="kit-heading">
      <h3 {id}>
        <button type="button" class="kit-toggle" aria-expanded={!collapsed} aria-controls={`${id}-choices`}
          onclick={() => collapsed ? collapsedSources.delete(key) : collapsedSources.add(key)}>
          <span>{group.name ?? catalogName(group.ref, options)}</span>
          <span class="kit-chevron" aria-hidden="true"></span>
        </button>
      </h3>
      {#if collapsed}
        {@const summary = summaryFor(group)}
        <div class="kit-summary">
          <p class="campaign-muted">{summary.title}</p>
          {#if summary.status}<p class:campaign-problem={summary.status === 'Da rivedere'} class:campaign-muted={summary.status !== 'Da rivedere'}>{summary.status}</p>{/if}
        </div>
      {/if}
    </div>
    <div id={`${id}-choices`} class="kit-panel" inert={collapsed} {@attach node => preserveFocus(node, () => collapsed)}>
      <div class="kit-panel-clip">
        <div class="kit-panel-content">
          {#each group.choices as choice (choice.id)}
            {@render choiceGroup(choice, !!group.received)}
          {/each}
          {#if group.received}
            {#if group.received.items.length || Object.keys(group.received.coins).length}
              {#if group.choices.length}
                <details>
                  <summary>Dotazione ricevuta</summary>
                  {@render grantDetails(group.received)}
                </details>
              {:else}
                {@render grantDetails(group.received)}
              {/if}
            {/if}
            {#each group.received.notes?.filter(note => !selectedNotes.has(note)) ?? [] as note (note)}
              <p class="kit-note">{note}</p>
            {/each}
          {/if}
          {#each group.choices as choice (choice.id)}
            {@render choiceComponents(choice, !!group.received)}
          {/each}
        </div>
      </div>
    </div>
  </section>
{/each}

<style>
  .kit-source { display: grid; min-width: 0; }
  .kit-source h3, .kit-source p { margin: 0; }
  .kit-heading { display: grid; gap: .2rem; min-width: 0; overflow-wrap: anywhere; }
  .kit-toggle {
    display: flex; align-items: center; justify-content: space-between; gap: .6rem;
    width: 100%; min-height: 2.75rem; padding: 0;
    border: 0; background: transparent; color: inherit; font: inherit; text-align: start; cursor: pointer;
  }
  .kit-toggle:focus-visible { outline: 2px solid var(--focus); outline-offset: 2px; }
  .kit-chevron {
    flex-shrink: 0; width: .55rem; height: .55rem; margin-inline: .35rem;
    border-block-end: 2px solid; border-inline-end: 2px solid;
    transform: rotate(45deg); transition: transform var(--duration-normal) var(--ease-standard);
  }
  .kit-toggle[aria-expanded='true'] .kit-chevron { transform: rotate(225deg); }
  .kit-summary { display: flex; flex-wrap: wrap; column-gap: .8rem; }
  .kit-panel {
    display: grid; grid-template-rows: 1fr; margin-inline: -.25rem;
    transition: grid-template-rows var(--duration-normal) var(--ease-standard), visibility var(--duration-normal);
  }
  .kit-panel[inert] { grid-template-rows: 0fr; visibility: hidden; }
  .kit-panel-clip { min-block-size: 0; overflow: clip; }
  .kit-panel-content { display: grid; gap: .75rem; padding: .75rem .25rem .25rem; }
  .kit-panel-content:not(:has(> *)) { padding: 0; }
  @media (prefers-reduced-motion: reduce) {
    .kit-panel, .kit-chevron { transition: none; }
  }
  .kit-group { border: 0; min-width: 0; margin: 0; padding: 0; }
  legend { color: var(--muted); font-weight: 650; margin-block-end: .45rem; }
  .kit-variants { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 12rem), 1fr)); gap: .6rem; }
  .kit-option { position: relative; display: grid; grid-auto-rows: max-content; min-width: 0; gap: .35rem; padding: .6rem .7rem;
    border: 1px solid var(--border); border-radius: .65rem; overflow-wrap: anywhere; }
  .kit-option.current { border-color: var(--selection); background: color-mix(in srgb, var(--selection) 10%, var(--surface)); }
  .kit-option:has(input:focus-visible) { outline: 2px solid var(--focus); outline-offset: 2px; }
  .kit-option label { display: flex; min-block-size: 2.75rem; align-items: center; }
  .kit-option label::after { position: absolute; inset: 0; content: ''; cursor: pointer; }
  .kit-option label:has(input:disabled)::after { cursor: default; }
  .kit-option label input { position: absolute; width: 1px; height: 1px; clip-path: inset(50%); }
  .kit-option details { position: relative; z-index: 1; }
  .kit-funds { font-weight: 650; color: var(--gold); }
  .kit-items { display: grid; gap: .15rem; padding-inline-start: 1.1rem; margin: 0; font-size: .88rem; }
  .kit-note { padding-inline-start: .65rem; border-inline-start: 2px solid var(--border); font-size: .9rem; }
  .kit-component { display: grid; gap: .75rem; border-inline-start: 2px solid var(--border); padding-inline-start: .7rem; }
  details summary { min-block-size: 2.75rem; align-content: center; cursor: pointer; }
</style>
