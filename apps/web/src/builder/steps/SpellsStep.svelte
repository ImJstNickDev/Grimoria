<script lang="ts">
  import Icon from '../../ui/Icon.svelte';
  import { tick } from 'svelte';
  import { catalogName, referenceKey } from '../api';
  import type { ChoiceReplacement, ChoiceView, EntryRef, ReplacementView, SpellPurpose } from '../api';
  import ChoiceTree from './ChoiceTree.svelte';
  import EntryDetails from './EntryDetails.svelte';
  import {
    changeSpellSelection, choiceQuota, compareSpellRanks, eligibleSpellOptions, poolCandidates, replacementOptions,
    spellPools, spellRankLabel, type SpellOption, type SpellRank,
  } from './spell-picker';
  import type { StepProps } from '../step-types';

  let {campaignId, catalogRevision, input, evaluation, options, disabled, pending, onChange}: StepProps = $props();
  const uid = $props.id();
  const spellChoices = $derived(evaluation?.choices.filter(choice => choice.step === 'spells') ?? []);
  const spellReplacements = $derived(evaluation?.replacements?.filter(rule => rule.kind === 'spell') ?? []);
  const {pools, declared} = $derived(spellPools(spellChoices, referenceKey));
  const grants = $derived([
    ...(evaluation?.grantedSpells ?? []).map(spell => ({
      ...spell, prepared: false, owner: undefined, ownerKey: '', releasesPreparation: false,
    })),
    ...(evaluation?.alwaysPreparedSpells ?? []).map(spell => ({
      ...spell, prepared: true, owner: spell.className ?? catalogName(spell.class, options), ownerKey: referenceKey(spell.class),
    })),
  ]);
  const slots = $derived((evaluation?.stats?.resources ?? []).filter(resource =>
    resource.maximum > 0 && resource.spellLevel != null &&
    (resource.key.startsWith('spell-slots.') || resource.key === 'pact-magic.slots')
  ).sort((a, b) => (a.spellLevel ?? 0) - (b.spellLevel ?? 0)));
  const regularSlots = $derived(slots.filter(slot => slot.key.startsWith('spell-slots.')));
  const pactSlots = $derived(slots.filter(slot => slot.key === 'pact-magic.slots'));
  const locked = $derived(disabled || pending || !evaluation);
  const overall = $derived(activeQuota(spellChoices));

  type SpellLink = {name: string; entry: EntryRef; spellLevel?: number | null};
  let originals = $state<Record<string, string>>({});
  let active = $state<{kind: 'pool' | 'replacement'; id: string}>();
  let query = $state('');
  let targetGroup = $state('');
  let inspected = $state<SpellLink>();
  let picker: HTMLDialogElement;
  let details: HTMLDialogElement;
  let searchField: HTMLInputElement;
  let results: HTMLDivElement;
  const activePool = $derived(active?.kind === 'pool' ? pools.find(pool => pool.id === active?.id) : undefined);
  const activeReplacement = $derived(active?.kind === 'replacement'
    ? spellReplacements.find(rule => rule.id === active?.id) : undefined);
  const currentOriginal = $derived(activeReplacement ? findOriginal(activeReplacement) : undefined);
  const activeCandidates = $derived(poolCandidates(activePool, input.choices, spellChoices, referenceKey,
    (choiceId, option) => effectiveSpell(choiceId, option).entry));
  const available = $derived(activePool
    ? [...activeCandidates.values()]
        .filter(row => !targetGroup || row.groups.some(group => group.id === targetGroup))
        .map(row => row.option)
    : activeReplacement && currentOriginal
      ? replacementOptions(activeReplacement, currentOriginal.choice.id, currentOriginal.option) : []);
  const eligible = $derived(eligibleSpellOptions(available, query));
  const pickerRanks = $derived([...new Set(eligible.map(option => option.spellLevel ?? null))].sort(compareSpellRanks));
  const chosenReplacement = $derived(activeReplacement ? input.replacements?.[activeReplacement.id]?.newOption : undefined);
  const pickerQuota = $derived(activePool ? activeQuota(activePool.choices) : undefined);
  const pickerLabel = $derived(activePool?.label ?? replacementLabel(activeReplacement));
  const replacementChanges = $derived(new Map(
    (evaluation?.appliedReplacements ?? []).flatMap(change => {
      const replacement = input.replacements?.[change.id];
      return replacement
        ? [[candidateKey(replacement.choiceId, replacement.oldOption), {id: change.id, optionId: replacement.newOption}] as const]
        : [];
    })
  ));

  const poolViews = $derived(pools.map(pool => {
    const chosen = pool.choices.flatMap(choice => {
      const ids = input.choices[choice.id] ?? [];
      return eligibleSpellOptions(choice.options.filter(option => ids.includes(option.id)))
        .map(option => ({original: option, effective: effectiveSpell(choice.id, option), choice}))
        .filter(selection => !isReleasedPreparation(choice.source, pool.purpose, selection.effective.entry));
    });
    const ranks = new Set<SpellRank>();
    for (const choice of pool.choices) {
      for (const option of choice.options) {
        if (option.entry && (option.available || option.issues.every(issue => issue.code !== 'reference_unavailable'))) {
          ranks.add(option.spellLevel ?? null);
        }
      }
    }
    for (const selection of chosen) ranks.add(selection.effective.spellLevel ?? null);
    if (!ranks.size) ranks.add(pool.purpose === 'cantrips' ? 0 : null);
    const stale = pool.choices.flatMap(choice => {
      const ids = input.choices[choice.id] ?? [];
      const availableIds = new Set(choice.options.filter(option => option.available).map(option => option.id));
      const valid = ids.filter(id => availableIds.has(id));
      return ids.length > valid.length ? [{choice, valid}] : [];
    });
    const quota = activeQuota(pool.choices);
    return {pool, ranks, chosen, stale, quota};
  }));
  const mainRanks = $derived([...new Set([
    ...poolViews.flatMap(view => [...view.ranks]), ...grants.map(grant => grant.spellLevel ?? null),
  ])].sort(compareSpellRanks));
  const sourceQuotas = $derived([...new Map(spellChoices.map(choice => [referenceKey(choice.source), choice])).values()]
    .map(choice => ({
      key: referenceKey(choice.source),
      name: sourceName(choice),
      quota: activeQuota(spellChoices.filter(other => referenceKey(other.source) === referenceKey(choice.source))),
    })));

  function candidateKey(choiceId: string, optionId: string) {
    return JSON.stringify([choiceId, optionId]);
  }

  function sourceName(source: {source: EntryRef; sourceName?: string}) {
    return source.sourceName ?? catalogName(source.source, options);
  }

  function replacementLabel(rule?: ReplacementView) {
    return rule?.selectionTrack?.endsWith('/spell-cantrips')
      ? 'Sostituzione di un trucchetto' : 'Sostituzione di un incantesimo';
  }

  function isReleasedPreparation(source: EntryRef, purpose: SpellPurpose | undefined, entry: EntryRef) {
    return purpose === 'prepared' && grants.some(grant => grant.releasesPreparation &&
      grant.ownerKey === referenceKey(source) && referenceKey(grant.entry) === referenceKey(entry));
  }

  function activeQuota(choices: readonly ChoiceView[]) {
    const quota = choiceQuota(choices, input.choices);
    let released = 0;
    if (grants.some(grant => grant.releasesPreparation)) {
      for (const choice of choices) {
        if (choice.spellPurpose !== 'prepared') continue;
        const ids = input.choices[choice.id] ?? [];
        for (const option of choice.options) {
          if (!option.available || !option.entry || !ids.includes(option.id)) continue;
          const current = effectiveSpell(choice.id, {...option, entry: option.entry});
          if (isReleasedPreparation(choice.source, choice.spellPurpose, current.entry)) released++;
        }
      }
    }
    return {...quota, selected: quota.selected - released, maximum: quota.maximum - released};
  }

  function acquisition(choice: {source: EntryRef; level: number}) {
    const levels = evaluation?.levels ?? [];
    const step = choice.source.entryId.startsWith('class.')
      ? levels.slice().reverse().find(level => level.level <= choice.level && referenceKey(level.class) === referenceKey(choice.source))
      : choice.source.entryId.startsWith('subclass.') ? levels.find(level => level.level === choice.level) : undefined;
    if (step) {
      return step.classLevel === choice.level ? `Livello di classe ${step.classLevel}`
        : `Livello di classe ${step.classLevel} · personaggio ${choice.level}`;
    }
    return `Livello del personaggio ${choice.level}`;
  }

  function effectiveSpell(choiceId: string, initial: SpellOption): SpellOption {
    let next = replacementChanges.get(candidateKey(choiceId, initial.id));
    let current = initial;
    while (next) {
      const {id, optionId} = next;
      const option = spellReplacements.find(rule => rule.id === id)?.options
        .find(option => option.id === optionId);
      if (option?.entry) current = {...option, entry: option.entry};
      next = replacementChanges.get(candidateKey(id, optionId));
    }
    return current;
  }

  function originalsFor(rule: ReplacementView) {
    return rule.candidates.flatMap(choice => choice.options.flatMap(option => option.entry
      ? [{choice, option: {...option, entry: option.entry}, key: candidateKey(choice.id, option.id)}] : []))
      .sort((a, b) => compareSpellRanks(a.option.spellLevel ?? null, b.option.spellLevel ?? null) ||
        a.option.name.localeCompare(b.option.name, 'it'));
  }

  function findOriginal(rule: ReplacementView) {
    const saved = input.replacements?.[rule.id];
    const key = saved ? candidateKey(saved.choiceId, saved.oldOption) : originals[rule.id];
    return originalsFor(rule).find(option => option.key === key);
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

  function toggle(option: SpellOption) {
    if (locked) return;
    if (activePool) {
      const item = activeCandidates.get(referenceKey(option.entry));
      const target = item?.selected ?? item?.targets.find(row => !targetGroup || row.choice.id === targetGroup);
      if (!target) return;
      const selection = changeSpellSelection(target.choice, input.choices[target.choice.id] ?? [], target.optionId);
      if (selection) updateChoice(target.choice.id, selection);
    } else if (activeReplacement && currentOriginal) {
      const replacementId = activeReplacement.id;
      originals = {...originals, [replacementId]: currentOriginal.key};
      if (chosenReplacement === option.id) {
        changeReplacement(replacementId);
      } else if (!chosenReplacement && available.some(row => row.id === option.id)) {
        changeReplacement(replacementId, {
          choiceId: currentOriginal.choice.id, oldOption: currentOriginal.option.id, newOption: option.id,
        });
      }
    }
  }

  function updateChoice(id: string, selection: string[]) {
    if (locked) return;
    onChange({...input, choices: {...input.choices, [id]: selection}});
  }

  async function openPicker(kind: NonNullable<typeof active>['kind'], id: string, rank?: SpellRank) {
    if (locked) return;
    active = {kind, id};
    query = '';
    targetGroup = '';
    await tick();
    if (locked || (!activePool && !(activeReplacement && currentOriginal))) return;
    picker.showModal();
    searchField.focus({preventScroll: true});
    results.scrollTop = results.querySelector<HTMLElement>(`[data-rank="${rank}"]`)?.offsetTop ?? 0;
  }

  async function inspect(spell: SpellLink) {
    if (locked) return;
    inspected = spell;
    await tick();
    if (inspected && !locked) details.showModal();
    else inspected = undefined;
  }

  $effect(() => {
    if (!pending && inspected && details?.open) {
      const key = referenceKey(inspected.entry);
      const matches = (entry?: EntryRef | null) => entry && referenceKey(entry) === key;
      if (!grants.some(grant => matches(grant.entry)) && !available.some(option => matches(option.entry)) &&
          !poolViews.some(view => view.chosen.some(selection => matches(selection.effective.entry))) &&
          !spellReplacements.some(rule => findOriginal(rule) && matches(findOriginal(rule)?.option.entry))) details.close();
    }
    if (active && !activePool && !(activeReplacement && currentOriginal) && picker?.open && !pending) picker.close();
  });
</script>

{#snippet quotaCount(quota: ReturnType<typeof choiceQuota>)}
  <strong>{quota.selected} / {quota.maximum}</strong>
  <span>{quota.required ? `· ${quota.required} da scegliere` : quota.selected < quota.maximum ? '· scelta facoltativa' : '· completo'}</span>
{/snippet}

{#snippet spellLink(spell: SpellLink)}
  <button class="spell-name" type="button" aria-disabled={locked} onclick={() => inspect(spell)}>{spell.name}</button>
{/snippet}

{#snippet slotsByRank(resources: typeof slots, label?: string)}
  <div class="spell-slot-group">
    {#if label}<h4>{label}</h4>{/if}
    <dl>
      {#each resources as slot (slot.key)}
        <div>
          <dt>{slot.spellLevel}ª<span class="visually-hidden">&nbsp;cerchia</span></dt>
          <dd>{slot.maximum}<span class="visually-hidden">&nbsp;slot</span></dd>
        </div>
      {/each}
    </dl>
  </div>
{/snippet}

{#if spellChoices.length}
  <div class="spell-overview">
    <strong>Quota complessiva</strong>
    <p aria-live="polite">{@render quotaCount(overall)}</p>
    {#if sourceQuotas.length > 1}
      <ul class="source-quotas">
        {#each sourceQuotas as source (source.key)}
          <li>{source.name} <span class="campaign-muted">{@render quotaCount(source.quota)}</span></li>
        {/each}
      </ul>
    {/if}
  </div>
{/if}

{#if slots.length}
  <section class="spell-slots" aria-labelledby={uid + '-slots'}>
    <h3 id={uid + '-slots'}><span class="spell-slot-icon"><Icon name="spell-slot" /></span>Slot per cerchia</h3>
    {#if regularSlots.length}
      {@render slotsByRank(regularSlots, pactSlots.length ? 'Slot condivisi' : undefined)}
    {/if}
    {#if pactSlots.length}
      {@render slotsByRank(pactSlots, 'Magia del Patto')}
    {/if}
  </section>
{/if}

{#each mainRanks as rank (rank)}
  <section class="spell-rank" aria-labelledby={uid + '-rank-' + rank}>
    <h3 id={uid + '-rank-' + rank}>{spellRankLabel(rank)}</h3>
    {#each grants.filter(grant => (grant.spellLevel ?? null) === rank) as grant (referenceKey(grant.source) + ':' + referenceKey(grant.entry) + ':' + grant.ownerKey + ':' + (grant.grantPath ?? ''))}
      <div class="spell-grant">
        {@render spellLink(grant)}
        <small class="campaign-muted">
          {grant.prepared ? 'Sempre preparato' : 'Concesso'} · {sourceName(grant)}{grant.owner && grant.owner !== sourceName(grant) ? ` · ${grant.owner}` : ''}
          {#if grant.grantLevel} · Livello {grant.grantLevel}{/if}
          {grant.releasesPreparation ? ' · Libera un posto di preparazione' : ''}
        </small>
      </div>
    {/each}
    {#each poolViews.filter(view => view.ranks.has(rank)) as {pool, ranks, chosen, stale, quota} (pool.id)}
      <fieldset class="spell-group">
        <legend>{pool.label}</legend>
        <div class="spell-group-heading">
          <span>{sourceName(pool)}{pool.choices.length === 1 ? ` · ${acquisition(pool.choices[0])}` : ''}</span>
          <span class="campaign-muted">{@render quotaCount(quota)}{ranks.size > 1 ? ' · quota condivisa fra i livelli' : ''}</span>
        </div>
        {#if chosen.some(selection => (selection.effective.spellLevel ?? null) === rank)}
          <ul class="spell-selected" aria-label="Selezioni">
            {#each chosen.filter(selection => (selection.effective.spellLevel ?? null) === rank) as {original, effective, choice} (candidateKey(choice.id, original.id))}
              <li>
                {@render spellLink(effective)}
                {#if pool.choices.length > 1}<small class="campaign-muted">{acquisition(choice)}</small>{/if}
              </li>
            {/each}
          </ul>
        {/if}
        <div class="campaign-actions">
          <button type="button" aria-disabled={locked} onclick={() => openPicker('pool', pool.id, rank)}>Apri il Compendium</button>
          {#each stale as {choice, valid} (choice.id)}
            {#if !pending && rank === [...ranks].sort(compareSpellRanks)[0]}
              <button type="button" disabled={locked} onclick={() => updateChoice(choice.id, valid)}>
                Rimuovi scelte non disponibili{pool.choices.length > 1 ? ` · ${acquisition(choice)}` : ''}
              </button>
            {/if}
          {/each}
        </div>
      </fieldset>
    {/each}
  </section>
{/each}

{#if declared.length}
  <ChoiceTree {campaignId} {catalogRevision} {input} {options} {onChange} {disabled} {pending} choices={declared} groupBySource />
{/if}

{#each spellReplacements as rule, index (rule.id)}
  {@const original = findOriginal(rule)}
  {@const value = input.replacements?.[rule.id]}
  {@const replacement = original && eligibleSpellOptions(replacementOptions(rule, original.choice.id, original.option)).find(option => option.id === value?.newOption)}
  <fieldset class="spell-group">
    <legend>{replacementLabel(rule)}</legend>
    <div class="spell-group-heading">
      <span>{sourceName(rule)} · {acquisition(rule)}</span>
      <span class="campaign-muted">{replacement ? 'Sostituzione selezionata' : 'Facoltativa'}</span>
    </div>
    <div class="campaign-form">
      <label for={uid + '-original-' + index}>Incantesimo da sostituire</label>
      <select id={uid + '-original-' + index} value={original?.key ?? ''} disabled={locked}
        onchange={(event) => selectOriginal(rule, event.currentTarget.value)}>
        <option value="">Mantieni gli incantesimi attuali</option>
        {#each originalsFor(rule) as item (item.key)}
          <option value={item.key}>{item.option.name} · {spellRankLabel(item.option.spellLevel ?? null)} · {sourceName(item.choice)} · {acquisition(item.choice)}</option>
        {/each}
      </select>
    </div>
    {#if original}
      <p>Da sostituire {@render spellLink(original.option)}</p>
    {/if}
    {#if replacement}<p>Al suo posto {@render spellLink(replacement)}</p>{/if}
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

{#if evaluation && !spellChoices.length && !spellReplacements.length && !grants.length && !slots.length}
  <p class="campaign-muted">Nessuna scelta di incantesimi per questa progressione.</p>
{/if}

<!-- A queued close event can arrive after the dialog has reopened. -->
<dialog class="spell-dialog" bind:this={picker} aria-labelledby={uid + '-picker-title'} onclose={(event) => {
  if (!event.currentTarget.open) active = undefined;
}}>
  <div class="spell-picker-panel">
    <header class="spell-dialog-heading">
      <div>
        <h3 id={uid + '-picker-title'}>Compendium · {pickerLabel}</h3>
        {#if activePool}
          <p class="campaign-muted">{sourceName(activePool)}{activePool.choices.length === 1 ? ` · ${acquisition(activePool.choices[0])}` : ''}</p>
        {/if}
        {#if activeReplacement && currentOriginal}
          <p class="campaign-muted">{sourceName(activeReplacement)} · {acquisition(activeReplacement)} · Sostituisci {currentOriginal.option.name}</p>
        {/if}
      </div>
      <div class="campaign-actions"><button type="button" onclick={() => picker.close()}>Chiudi il Compendium</button></div>
    </header>
    <div class="spell-filters">
      <div class="campaign-form">
        <label for={uid + '-search'}>Cerca</label>
        <input id={uid + '-search'} type="search" bind:this={searchField} bind:value={query} autocomplete="off" />
      </div>
      {#if activePool && activePool.choices.length > 1}
        <details class="spell-acquisition-options">
          <summary>{targetGroup ? 'Gruppo di acquisizione selezionato' : 'Filtra per acquisizione'}</summary>
          <div class="campaign-form">
            <label for={uid + '-acquisition'}>Gruppo di acquisizione</label>
            <select id={uid + '-acquisition'} bind:value={targetGroup}>
              <option value="">Primo gruppo compatibile</option>
              {#each activePool.choices as choice (choice.id)}
                <option value={choice.id}>{acquisition(choice)} ({choiceQuota([choice], input.choices).selected} / {choice.max})</option>
              {/each}
            </select>
          </div>
        </details>
      {/if}
    </div>
    <p class="campaign-muted" aria-live="polite">
      {pickerQuota?.selected ?? (chosenReplacement && available.some(option => option.id === chosenReplacement) ? 1 : 0)} / {pickerQuota?.maximum ?? 1} selezionati
    </p>
    <div class="spell-results" bind:this={results} aria-busy={pending || undefined}>
      {#each pickerRanks as rank (rank)}
        <section class="spell-picker-rank" data-rank={String(rank)}>
          <h4>{spellRankLabel(rank)}</h4>
          <ul class="spell-options">
            {#each eligible.filter(option => (option.spellLevel ?? null) === rank) as option (referenceKey(option.entry))}
              {@const entry = activeCandidates.get(referenceKey(option.entry))}
              {@const selected = activePool ? Boolean(entry?.selected) : chosenReplacement === option.id}
              {@const target = entry?.selected ?? entry?.targets.find(row => !targetGroup || row.choice.id === targetGroup)}
              <li>
                <div>
                  {@render spellLink(option)}
                  {#if activePool && activePool.choices.length > 1 && target}
                    <small class="campaign-muted spell-acquisition">{acquisition(target.choice)}</small>
                  {:else if entry?.acquiredElsewhere && activePool?.purpose === 'book'}
                    <small class="campaign-muted spell-acquisition">Già nel libro</small>
                  {/if}
                  {#if activePool && selected && isReleasedPreparation(activePool.source, activePool.purpose, option.entry)}
                    <small class="campaign-muted spell-acquisition">Ora sempre preparato</small>
                  {/if}
                </div>
                {#if selected || (activePool ? target : !chosenReplacement)}
                  <div class="campaign-actions">
                    <button type="button" aria-disabled={locked} aria-label={`${selected ? 'Rimuovi' : 'Aggiungi'} ${option.name}`}
                      onclick={() => toggle(option)}>{selected ? 'Rimuovi' : 'Aggiungi'}</button>
                  </div>
                {/if}
              </li>
            {/each}
          </ul>
        </section>
      {:else}
        <p class="campaign-muted">{query.trim() ? 'Nessun incantesimo idoneo corrisponde alla ricerca.' : 'Nessun incantesimo idoneo in questo gruppo.'}</p>
      {/each}
    </div>
  </div>
</dialog>

<dialog class="spell-dialog" bind:this={details} aria-labelledby={uid + '-detail-title'} onclose={(event) => {
  if (!event.currentTarget.open) inspected = undefined;
}}>
  <div class="spell-detail-panel">
    <header class="spell-dialog-heading">
      <h3 id={uid + '-detail-title'}>{inspected?.name ?? 'Dettagli del Compendium'}</h3>
      <div class="campaign-actions"><button type="button" onclick={() => details.close()}>{active ? 'Torna alla ricerca' : 'Chiudi il dettaglio'}</button></div>
    </header>
    {#if inspected}
      {#key referenceKey(inspected.entry)}
        <EntryDetails {campaignId} {catalogRevision} reference={inspected.entry} />
      {/key}
    {/if}
  </div>
</dialog>

<style>
  .spell-overview, .spell-rank, .spell-group, .spell-slots, .spell-detail-panel { display: grid; gap: .65rem; min-width: 0; }
  .spell-overview { grid-template-columns: minmax(0, 1fr) auto; align-items: baseline; }
  .spell-overview > p { text-align: end; }
  .source-quotas { grid-column: 1 / -1; display: flex; flex-wrap: wrap; gap: .4rem 1rem; list-style: none; margin: 0; padding: 0; font-size: .88rem; }
  .source-quotas li { display: flex; flex-wrap: wrap; gap: .3rem; }
  .spell-rank, .spell-slots { border-block-start: 1px solid var(--border); padding-block-start: .8rem; }
  .spell-rank h3, .spell-slots h3 { margin: 0; font: 1.5rem/1.1 var(--heading); }
  .spell-group { margin: 0; padding: .5rem .75rem .75rem; border: 1px solid var(--border); border-radius: .4rem; }
  .spell-group legend { padding-inline: .35rem; font-weight: 650; }
  .spell-group-heading, .spell-dialog-heading { display: flex; flex-wrap: wrap; align-items: baseline; justify-content: space-between; gap: .45rem .7rem; }
  .spell-group-heading, .spell-dialog-heading p { font-size: .88rem; }
  p, .spell-dialog-heading h3 { margin: 0; }
  .spell-dialog-heading h3 { font: 1.58rem/1.1 var(--heading); }
  .spell-dialog-heading p { margin-block-start: .3rem; }
  .spell-grant { display: flex; flex-wrap: wrap; align-items: baseline; column-gap: .65rem; }
  .spell-selected { display: flex; flex-wrap: wrap; gap: .1rem 1rem; margin: 0; padding: 0; list-style: none; }
  .spell-selected li { display: flex; align-items: baseline; flex-wrap: wrap; column-gap: .35rem; }
  .spell-slot-icon { margin-inline-end: .4em; color: var(--gold); }
  .spell-slot-group { display: grid; gap: .3rem; }
  .spell-slot-group h4 { margin: 0; font-size: .85rem; font-weight: 600; }
  .spell-slot-group dl { display: flex; flex-wrap: wrap; gap: .3rem; margin: 0; }
  .spell-slot-group dl > div {
    display: flex;
    align-items: baseline;
    gap: .3rem;
    padding: .15rem .4rem;
    border: 1px solid var(--border);
    border-radius: .35rem;
    font-variant-numeric: var(--numeric);
  }
  .spell-slot-group dt { color: var(--muted); }
  .spell-slot-group dd { margin: 0; border-inline-start: 1px solid var(--border); padding-inline-start: .3rem; font-weight: 600; }
  .visually-hidden { position: absolute; width: 1px; height: 1px; padding: 0; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
  .spell-dialog {
    box-sizing: border-box;
    width: min(41rem, calc(100% - 1.5rem));
    max-height: calc(100% - 1.5rem);
    padding: clamp(.85rem, 3vw, 1.25rem);
    border: 1px solid var(--border);
    border-radius: .45rem;
    background: var(--raised);
    color: var(--ink);
    box-shadow: var(--shadow);
  }
  .spell-dialog::backdrop { background: var(--backdrop); }
  .spell-picker-panel { display: grid; grid-template-rows: auto auto auto minmax(0, 1fr); gap: .7rem; height: min(35rem, calc(100dvh - 4.5rem)); }
  .spell-filters { display: grid; gap: .4rem; }
  .spell-acquisition-options summary { width: fit-content; color: var(--gold); padding-block: .45rem; cursor: pointer; }
  .spell-acquisition-options .campaign-form { margin-block-start: .25rem; }
  .spell-results { position: relative; overflow: auto; overscroll-behavior: contain; scrollbar-gutter: stable; }
  .spell-picker-rank { margin-block-end: .65rem; }
  .spell-picker-rank h4 { border-block: 1px solid var(--border); margin: 0; padding: .45rem .2rem; }
  .spell-options { margin: 0; padding: 0; list-style: none; }
  .spell-options li { display: flex; flex-wrap: wrap; gap: .35rem .7rem; align-items: center; justify-content: space-between; padding: .28rem .2rem; border-block-end: 1px solid var(--border); }
  .spell-acquisition { display: block; padding-block-end: .35rem; }
  .spell-name { min-height: 2.75rem; padding: .3rem .1rem; border: 0; background: transparent; color: var(--gold); font: inherit; text-align: start; text-decoration: underline; cursor: pointer; overflow-wrap: anywhere; }
  .campaign-actions button { min-height: 2.75rem; }
  [aria-disabled='true'] { opacity: .7; cursor: default; }
</style>
