<script lang="ts">
  import { tick } from 'svelte';
  import { catalogName, referenceKey } from '../api';
  import type { ChoiceReplacement, ReplacementView } from '../api';
  import EntryDetails from './EntryDetails.svelte';
  import { changeSpellSelection, eligibleSpellOptions } from './spell-picker';
  import type { StepProps } from '../step-types';

  let {campaignId, catalogRevision, input, evaluation, options, disabled, pending, onChange}: StepProps = $props();
  const uid = $props.id();
  const spellChoices = $derived(evaluation?.choices.filter(choice => choice.step === 'spells') ?? []);
  const spellReplacements = $derived(evaluation?.replacements?.filter(rule => rule.kind === 'spell') ?? []);
  const locked = $derived(disabled || pending || !evaluation);
  const replaceLabel = 'Sostituzione di un incantesimo';

  let originals = $state<Record<string, string>>({});
  let active = $state<{kind: 'choice' | 'replacement'; id: string}>();
  let query = $state('');
  let inspectedId = $state('');
  let picker: HTMLDialogElement;
  let details: HTMLDialogElement;
  let searchField: HTMLInputElement;
  const activeChoice = $derived(active?.kind === 'choice' ? spellChoices.find(choice => choice.id === active?.id) : undefined);
  const activeReplacement = $derived(active?.kind === 'replacement' ? spellReplacements.find(rule => rule.id === active?.id) : undefined);
  const currentOriginal = $derived(activeReplacement ? findOriginal(activeReplacement) : undefined);
  const available = $derived(activeChoice ? eligibleSpellOptions(activeChoice.options) : activeReplacement && currentOriginal ?
    replacementOptions(activeReplacement, currentOriginal.option.entry.entryId) : []);
  const eligible = $derived(query ? eligibleSpellOptions(available, query) : available);
  const currentIds = $derived(activeChoice ? input.choices[activeChoice.id] ?? [] :
    activeReplacement && input.replacements?.[activeReplacement.id] ? [input.replacements[activeReplacement.id].newOption] : []);
  const selectedCount = $derived(available.filter(option => currentIds.includes(option.id)).length);
  const inspected = $derived(available.find(option => option.id === inspectedId));
  const limit = $derived(activeChoice?.max ?? 1);
  const label = $derived(activeChoice?.label ?? replaceLabel);

  const candidateKey = (choiceId: string, optionId: string) => JSON.stringify([choiceId, optionId]);

  function candidates(rule: ReplacementView) {
    return rule.candidates.flatMap(choice => choice.options.flatMap(option => option.entry ?
      [{choice, option: {...option, entry: option.entry}, key: candidateKey(choice.id, option.id)}] : []));
  }

  function findOriginal(rule: ReplacementView) {
    const saved = input.replacements?.[rule.id];
    const key = saved ? candidateKey(saved.choiceId, saved.oldOption) : originals[rule.id];
    return candidates(rule).find(option => option.key === key);
  }

  function replacementOptions(rule: ReplacementView, oldEntryId: string) {
    return eligibleSpellOptions(rule.options).filter(option => option.entry.entryId !== oldEntryId);
  }

  function changeReplacement(id: string, next?: ChoiceReplacement) {
    if (locked) return;
    const replacements = {...input.replacements};
    if (next) replacements[id] = next;
    else delete replacements[id];
    onChange({...input, replacements});
  }

  function selectOriginal(rule: ReplacementView, key: string) {
    if (locked) return;
    originals = {...originals, [rule.id]: key};
    if (input.replacements?.[rule.id]) changeReplacement(rule.id);
  }

  function toggle(id: string) {
    if (locked) return;
    if (activeChoice) {
      const selection = changeSpellSelection(activeChoice, currentIds, id);
      if (selection) updateChoice(activeChoice.id, selection);
    } else if (activeReplacement && currentOriginal) {
      const replacementId = activeReplacement.id;
      originals = {...originals, [replacementId]: currentOriginal.key};
      if (currentIds.includes(id)) {
        changeReplacement(replacementId);
      } else if (currentIds.length < limit && available.some(option => option.id === id)) {
        changeReplacement(replacementId, {
          choiceId: currentOriginal.choice.id, oldOption: currentOriginal.option.id, newOption: id,
        });
      }
    }
  }

  function updateChoice(id: string, selection: string[]) {
    if (locked) return;
    onChange({...input, choices: {...input.choices, [id]: selection}});
  }

  async function openPicker(kind: NonNullable<typeof active>['kind'], id: string) {
    if (locked) return;
    active = {kind, id};
    query = '';
    await tick();
    if (locked || (!activeChoice && !(activeReplacement && currentOriginal))) return;
    picker.showModal();
    searchField.focus({preventScroll: true});
  }

  async function inspect(id: string) {
    if (locked || !eligible.some(option => option.id === id)) return;
    inspectedId = id;
    await tick();
    if (inspected && !locked) details.showModal();
    else inspectedId = '';
  }

  $effect(() => {
    if (inspectedId && !inspected && details?.open) details.close();
    if (active && !activeChoice && !(activeReplacement && currentOriginal) && picker?.open && !pending) picker.close();
  });
</script>

{#if spellChoices.length || spellReplacements.length || evaluation?.alwaysPreparedSpells?.length}
  <div class="spell-groups">
    {#if evaluation?.alwaysPreparedSpells?.length}
      <fieldset class="spell-group">
        <legend>Sempre preparati</legend>
        <ul class="spell-automatic">
          {#each evaluation.alwaysPreparedSpells as spell (referenceKey(spell.class) + ':' + referenceKey(spell.entry))}
            <li><span>{spell.name}</span> <small class="campaign-muted">{catalogName(spell.class, options)}</small></li>
          {/each}
        </ul>
      </fieldset>
    {/if}
    {#each spellChoices as choice (choice.id)}
      {@const selected = input.choices[choice.id] ?? []}
      {@const available = eligibleSpellOptions(choice.options)}
      {@const valid = available.filter(option => selected.includes(option.id))}
      {@const validIds = new Set(valid.map(option => option.id))}
      {@const missing = selected.filter(id => !validIds.has(id)).length}
      <fieldset class="spell-group">
        <legend>{choice.label}</legend>
        <div class="spell-group-heading">
          <span class="campaign-muted">{catalogName(choice.source, options)} · livello {choice.level}</span>
          <span aria-live="polite">{valid.length} / {choice.max} selezionati</span>
        </div>
        {#if choice.min !== choice.max}
          <p class="campaign-muted">Scegli da {choice.min} a {choice.max}.</p>
        {/if}
        {#if valid.length}
          <ul class="spell-selected" aria-label="Selezioni">{#each valid as option (option.id)}<li>{option.name}</li>{/each}</ul>
        {/if}
        <div class="campaign-actions">
          <button type="button" aria-disabled={locked} onclick={() => openPicker('choice', choice.id)}>Apri il Compendium</button>
          {#if missing && !pending}
            <button type="button" disabled={locked} onclick={() => updateChoice(choice.id, selected.filter(id => validIds.has(id)))}>
              Rimuovi {missing === 1 ? 'la selezione non disponibile' : 'le selezioni non disponibili'}
            </button>
          {/if}
        </div>
      </fieldset>
    {/each}
    {#each spellReplacements as rule, index (rule.id)}
      {@const original = findOriginal(rule)}
      {@const value = input.replacements?.[rule.id]}
      {@const replacement = original && replacementOptions(rule, original.option.entry.entryId).find(option => option.id === value?.newOption)}
      <fieldset class="spell-group">
        <legend>{replaceLabel}</legend>
        <div class="spell-group-heading">
          <span class="campaign-muted">{catalogName(rule.source, options)} · livello {rule.level}</span>
          <span aria-live="polite">{replacement ? 1 : 0} / 1 · facoltativa</span>
        </div>
        <div class="campaign-form">
          <label for={uid + '-original-' + index}>Incantesimo da sostituire</label>
          <select id={uid + '-original-' + index} value={original?.key ?? ''} disabled={locked}
            onchange={(event) => selectOriginal(rule, event.currentTarget.value)}>
            <option value="">Mantieni gli incantesimi attuali</option>
            {#each candidates(rule) as item (item.key)}
              <option value={item.key}>{item.option.name} · livello {item.choice.level}</option>
            {/each}
          </select>
        </div>
        {#if replacement}<p>{replacement.name}</p>{/if}
        <div class="campaign-actions">
          {#if original}
            <button type="button" aria-disabled={locked} onclick={() => openPicker('replacement', rule.id)}>Apri il Compendium</button>
          {/if}
          {#if value && !replacement && !pending}
            <button type="button" disabled={locked} onclick={() => selectOriginal(rule, '')}>Rimuovi la sostituzione non disponibile</button>
          {/if}
        </div>
      </fieldset>
    {/each}
  </div>
{:else if evaluation}
  <p class="campaign-muted">Nessuna scelta di incantesimi per questa progressione.</p>
{/if}

<dialog class="spell-dialog" bind:this={picker} aria-labelledby={uid + '-picker-title'} onclose={() => active = undefined}>
  <div class="spell-picker-panel">
    <header class="spell-dialog-heading">
      <h3 id={uid + '-picker-title'}>Compendium · {label}</h3>
      <div class="campaign-actions"><button type="button" onclick={() => picker.close()}>Chiudi il Compendium</button></div>
    </header>
    <div class="campaign-form">
      <label for={uid + '-search'}>Cerca</label>
      <input id={uid + '-search'} type="search" bind:this={searchField} bind:value={query} autocomplete="off" />
    </div>
    <p class="campaign-muted" aria-live="polite">{selectedCount} / {limit} selezionati</p>
    <div class="spell-results" aria-busy={pending || undefined}>
      {#if eligible.length}
        <ul class="spell-options">
          {#each eligible as option (option.id)}
            {@const selected = currentIds.includes(option.id)}
            <li>
              <button class="spell-name" type="button" aria-disabled={locked} onclick={() => inspect(option.id)}>{option.name}</button>
              {#if selected || currentIds.length < limit}
                <div class="campaign-actions">
                  <button type="button" aria-disabled={locked} aria-label={`${selected ? 'Rimuovi' : 'Aggiungi'} ${option.name}`}
                    onclick={() => toggle(option.id)}>{selected ? 'Rimuovi' : 'Aggiungi'}</button>
                </div>
              {/if}
            </li>
          {/each}
        </ul>
      {:else}
        <p class="campaign-muted">{query.trim() ? 'Nessun incantesimo idoneo corrisponde alla ricerca.' : 'Nessun incantesimo idoneo in questo gruppo.'}</p>
      {/if}
    </div>
  </div>
</dialog>

<dialog class="spell-dialog" bind:this={details} aria-labelledby={uid + '-detail-title'} onclose={() => inspectedId = ''}>
  <div class="spell-detail-panel">
    <header class="spell-dialog-heading">
      <h3 id={uid + '-detail-title'}>{inspected?.name ?? 'Dettagli del Compendium'}</h3>
      <div class="campaign-actions"><button type="button" onclick={() => details.close()}>Torna alla ricerca</button></div>
    </header>
    {#if inspected}
      {#key referenceKey(inspected.entry)}
        <EntryDetails {campaignId} {catalogRevision} reference={inspected.entry} />
      {/key}
    {/if}
  </div>
</dialog>

<style>
  .spell-groups, .spell-group, .spell-detail-panel { display: grid; gap: .75rem; min-width: 0; }
  .spell-group { margin: 0; padding: .8rem; border: 1px solid var(--border); border-radius: .4rem; }
  .spell-group legend { padding-inline: .35rem; font-weight: 650; }
  .spell-group-heading, .spell-dialog-heading { display: flex; flex-wrap: wrap; align-items: baseline; justify-content: space-between; gap: .5rem 1rem; }
  .spell-group-heading { font-size: .88rem; }
  p, .spell-dialog-heading h3 { margin: 0; }
  .spell-dialog-heading h3 { font: 1.65rem/1.1 var(--heading); }
  .spell-automatic { display: grid; gap: .35rem; margin: 0; padding-inline-start: 1.2rem; }
  .spell-selected { display: flex; flex-wrap: wrap; gap: .35rem 1rem; margin: 0; padding-inline-start: 1.2rem; }
  .spell-dialog {
    box-sizing: border-box;
    width: min(39rem, calc(100% - 1.5rem));
    max-height: calc(100% - 1.5rem);
    padding: clamp(.85rem, 3vw, 1.25rem);
    border: 1px solid var(--border);
    border-radius: .45rem;
    background: var(--raised);
    color: var(--ink);
  }
  .spell-dialog::backdrop { background: rgb(0 0 0 / .6); }
  .spell-picker-panel { display: grid; grid-template-rows: auto auto auto minmax(0, 1fr); gap: .75rem; height: min(34rem, calc(100dvh - 5rem)); }
  .spell-results { overflow: auto; overscroll-behavior: contain; }
  .spell-options { margin: 0; padding: 0; list-style: none; }
  .spell-options li { display: flex; flex-wrap: wrap; gap: .35rem .7rem; align-items: center; justify-content: space-between; padding: .35rem .2rem; border-block-end: 1px solid var(--border); }
  .spell-name { min-height: 2.75rem; padding: .3rem .1rem; border: 0; background: transparent; color: var(--gold); font: inherit; text-align: start; text-decoration: underline; cursor: pointer; }
  [aria-disabled='true'] { opacity: .7; cursor: default; }
</style>
