<script lang="ts">
  import { catalogName, referenceKey } from '../api';
  import type { ChoiceView, DerivedProficiency, EntryRef } from '../api';
  import { proficiencyLabel } from '../labels';
  import type { StepProps } from '../step-types';
  import ChoiceField from './ChoiceField.svelte';

  let {input, evaluation, options, disabled, pending, onChange}: StepProps = $props();
  type SourceGroup = {source: EntryRef; granted: DerivedProficiency[]; selected: DerivedProficiency[]; choices: ChoiceView[]};

  const groupLabels: Record<string, string> = {
    species: 'Specie', lineage: 'Lignaggio', class: 'Classe', subclass: 'Sottoclasse', background: 'Background',
    feature: 'Privilegio', trait: 'Tratto', feat: 'Talento',
  };
  const proficiencyKinds: Record<string, string> = {
    skill: 'Abilità', equipment: 'Strumento', tool: 'Strumento', tools: 'Strumento', 'artisan-tool': 'Strumento', language: 'Lingua',
    armor: 'Armatura', shield: 'Scudo', weapon: 'Arma',
    'saving-throw': 'Tiro salvezza',
  };

  const entries = $derived(new Map(options.map(option => [referenceKey(option.reference), option])));
  const groups = $derived.by(() => {
    const groups = new Map<string, SourceGroup>();
    const selectedFromSource = new Map<string, Set<string>>();
    function sourceGroup(source: EntryRef) {
      const key = referenceKey(source);
      let group = groups.get(key);
      if (!group) {
        group = {source, granted: [], selected: [], choices: []};
        groups.set(key, group);
      }
      return group;
    }
    for (const choice of evaluation?.choices ?? []) {
      if (choice.step !== 'proficiencies') continue;
      sourceGroup(choice.source).choices.push(choice);
      const retained = evaluation?.retainedChoices[choice.id] ?? [];
      const sourceKey = referenceKey(choice.source);
      const keys = selectedFromSource.get(sourceKey) ?? new Set<string>();
      for (const option of choice.options) {
        if (!retained.includes(option.id)) continue;
        for (const benefit of option.benefits ?? []) {
          if (benefit.kind === 'proficiency' && benefit.entry) keys.add(referenceKey(benefit.entry));
        }
        if (option.entry) keys.add(referenceKey(option.entry));
      }
      selectedFromSource.set(sourceKey, keys);
    }
    for (const proficiency of evaluation?.stats?.proficiencies ?? []) {
      for (const source of proficiency.sources) {
        const group = sourceGroup(source);
        const selected = proficiency.entry && selectedFromSource.get(referenceKey(source))?.has(referenceKey(proficiency.entry));
        (selected ? group.selected : group.granted).push(proficiency);
      }
    }
    const order = ['species', 'lineage', 'class', 'subclass', 'background'];
    const rank = (source: EntryRef) => {
      const index = order.indexOf(sourceKind(source));
      return index < 0 ? order.length : index;
    };
    return [...groups.values()].sort((left, right) => rank(left.source) - rank(right.source));
  });

  function sourceKind(source: EntryRef) {
    return entries.get(referenceKey(source))?.kind ?? source.entryId.split('.')[0];
  }

  function proficiencyKind(proficiency: DerivedProficiency) {
    const kind = proficiency.key.split('.')[0];
    const category = proficiency.entry && entries.get(referenceKey(proficiency.entry))?.proficiencyCategory?.trim();
    const categoryKey = category?.toLowerCase();
    if (categoryKey && Object.hasOwn(proficiencyKinds, categoryKey)) return proficiencyKinds[categoryKey];
    return proficiencyKinds[kind] ?? category;
  }
</script>

{#snippet proficiencyList(title: string, values: DerivedProficiency[])}
  {#if values.length}
    <div class="proficiency-list">
      <h4>{title}</h4>
      <ul>
        {#each values as proficiency (`${proficiency.key}/${proficiency.entry ? referenceKey(proficiency.entry) : ''}`)}
          <li>
            <span>{proficiency.entry ? catalogName(proficiency.entry, options) : proficiencyLabel(proficiency.key)}</span>
            {#if proficiency.entry && proficiencyKind(proficiency)}
              <small class="campaign-muted">{proficiencyKind(proficiency)}</small>
            {/if}
          </li>
        {/each}
      </ul>
    </div>
  {/if}
{/snippet}

{#if groups.length}
  <div class="proficiencies">
    {#each groups as group (referenceKey(group.source))}
      {@const chosen = group.choices.reduce((sum, choice) => sum + (evaluation?.retainedChoices[choice.id]?.length ?? 0), 0)}
      {@const minimum = group.choices.reduce((sum, choice) => sum + choice.min, 0)}
      {@const maximum = group.choices.reduce((sum, choice) => sum + choice.max, 0)}
      {@const summary = [
        groupLabels[sourceKind(group.source)] ?? 'Altra fonte',
        group.granted.length ? `${group.granted.length} ${group.granted.length === 1 ? 'concessa' : 'concesse'}` : '',
        group.choices.length ? `${chosen} / ${minimum === maximum ? maximum : `${minimum}–${maximum}`} ${chosen === 1 ? 'selezionata' : 'selezionate'}` : '',
      ].filter(Boolean).join(' · ')}
      <section class="builder-card proficiency-source">
        <header>
          <h3>{catalogName(group.source, options)}</h3>
          <p class="campaign-muted">{summary}</p>
        </header>
        {@render proficiencyList('Concesse', group.granted)}
        {@render proficiencyList('Selezionate', group.selected)}
        {#each group.choices as choice (choice.id)}
          <ChoiceField {choice} {input} {onChange} {disabled} {pending} />
        {/each}
      </section>
    {/each}
  </div>
{:else if evaluation}
  <p class="campaign-muted">Le fonti scelte non prevedono competenze o lingue in questa tappa.</p>
{/if}

<style>
  .proficiencies, .proficiency-source { display: grid; gap: 1rem; }
  header, .proficiency-list { display: grid; gap: .35rem; }
  header > *, h4 { margin: 0; }
  ul { list-style: none; padding: 0; margin: 0; display: flex; gap: .5rem; flex-wrap: wrap; }
  li { border: 1px solid var(--border, #ffffff24); border-radius: .55rem; padding: .45rem .65rem; display: grid; gap: .15rem; overflow-wrap: anywhere; }
</style>
