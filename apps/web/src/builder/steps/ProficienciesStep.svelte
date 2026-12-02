<script lang="ts">
  import { catalogName, referenceKey } from '../api';
  import type { ChoiceOption, ChoiceView, DerivedProficiency, EntryRef } from '../api';
  import { proficiencyLabel } from '../labels';
  import type { StepProps } from '../step-types';
  import ChoiceField from './ChoiceField.svelte';

  let {input, evaluation, options, disabled, pending, onChange}: StepProps = $props();

  const domains = ['Abilità', 'Lingue', 'Strumenti', 'Armature e scudi', 'Armi', 'Tiri salvezza'];
  const domainLabels: Record<string, string> = {
    skill: 'Abilità', language: 'Lingue', equipment: 'Strumenti', tool: 'Strumenti', tools: 'Strumenti', 'artisan-tool': 'Strumenti',
    'gaming-set': 'Strumenti', instrument: 'Strumenti',
    armor: 'Armature e scudi', shield: 'Armature e scudi', weapon: 'Armi',
    'saving-throw': 'Tiri salvezza', save: 'Tiri salvezza',
  };

  const entries = $derived(new Map(options.map(option => [referenceKey(option.reference), option])));
  const groups = $derived.by(() => {
    const groups = new Map<string, {values: DerivedProficiency[]; choices: ChoiceView[]}>();
    function group(domain: string) {
      let result = groups.get(domain);
      if (!result) {
        result = {values: [], choices: []};
        groups.set(domain, result);
      }
      return result;
    }
    for (const proficiency of evaluation?.stats?.proficiencies ?? []) {
      group(domainOf(proficiency.entry, proficiency.key)).values.push(proficiency);
    }
    for (const choice of evaluation?.choices ?? []) {
      if (choice.step !== 'proficiencies') continue;
      const domains = new Set(choice.options.flatMap(option => {
        const declared = (option.benefits ?? []).flatMap(benefit =>
          (benefit.kind === 'proficiency' || benefit.kind === 'expertise') && benefit.entry
            ? [domainOf(benefit.entry, benefit.entry.entryId, benefit.proficiencyCategory)] : []);
        if (declared.length || !option.entry) return declared;
        return [domainOf(option.entry, option.entry.entryId)];
      }));
      group(domains.size === 1 ? [...domains][0] : 'Scelte di competenza').choices.push(choice);
    }
    return [...domains, ...[...groups.keys()].filter(domain => !domains.includes(domain))]
      .flatMap(domain => {
        const data = groups.get(domain);
        return data ? [{domain, ...data}] : [];
      });
  });

  function proficiencyCategory(reference: EntryRef | null | undefined, declaredCategory?: string) {
    return declaredCategory?.trim() || (reference && entries.get(referenceKey(reference))?.proficiencyCategory?.trim());
  }

  function domainOf(reference: EntryRef | null | undefined, key: string, declaredCategory?: string) {
    const category = proficiencyCategory(reference, declaredCategory);
    const kind = key.split('.')[0];
    const categoryKey = category?.toLowerCase();
    if (categoryKey && Object.hasOwn(domainLabels, categoryKey)) return domainLabels[categoryKey];
    return category || domainLabels[kind] || 'Altre competenze';
  }

  function isSkillOrLanguage(entry: EntryRef | null | undefined, declaredCategory?: string) {
    const kind = entry?.entryId.split('.')[0];
    const category = proficiencyCategory(entry, declaredCategory)?.toLowerCase();
    return kind === 'skill' || kind === 'language' ||
      (kind === 'proficiency' && (category === 'skill' || category === 'language'));
  }

  function keepAtCapacity(option: ChoiceOption) {
    const training = option.benefits?.filter(benefit => benefit.kind === 'proficiency' || benefit.kind === 'expertise');
    if (training?.length) {
      return training.some(benefit => benefit.kind === 'proficiency' && isSkillOrLanguage(benefit.entry, benefit.proficiencyCategory));
    }
    return isSkillOrLanguage(option.entry);
  }

  function sourceNames(sources: EntryRef[]) {
    return sources.map(source => catalogName(source, options)).join(' · ');
  }
</script>

{#if groups.length}
  <div class="proficiencies">
    {#each groups as {domain, values, choices} (domain)}
      <section class="builder-card proficiency-domain">
        <h3>{domain}</h3>
        {#if values.length}
          <ul class="proficiency-list">
            {#each values as proficiency (proficiency.entry ? referenceKey(proficiency.entry) : proficiency.key)}
              <li>
                <span>{proficiency.entry ? catalogName(proficiency.entry, options) : proficiencyLabel(proficiency.key)}</span>
                {#if proficiency.sources.length}
                  <small class="campaign-muted">{sourceNames(proficiency.sources)}</small>
                {/if}
                {#if proficiency.expertiseSources?.length}
                  <small class="expertise">Maestria · {sourceNames(proficiency.expertiseSources)}</small>
                {/if}
              </li>
            {/each}
          </ul>
        {/if}
        {#each choices as choice (choice.id)}
          <div class="proficiency-choice">
            <p class="campaign-muted">{choice.sourceName ?? catalogName(choice.source, options)}</p>
            <ChoiceField {choice} {input} {onChange} {disabled} {pending} compact {keepAtCapacity}
              confirmed={evaluation?.retainedChoices[choice.id] ?? []} />
          </div>
        {/each}
      </section>
    {/each}
  </div>
{:else if evaluation}
  <p class="campaign-muted">Le fonti scelte non prevedono competenze o lingue in questa tappa.</p>
{/if}

<style>
  .proficiencies, .proficiency-domain { display: grid; gap: 12px; min-width: 0; }
  h3, .proficiency-choice p { margin: 0; }
  .proficiency-list { list-style: none; padding: 0; margin: 0; display: flex; gap: 8px; flex-wrap: wrap; }
  li { border: 1px solid var(--border); border-radius: 8px; padding: 4px 8px; display: grid; grid-template-columns: minmax(0, 1fr); gap: 4px; overflow-wrap: break-word; max-width: 100%; min-width: 0; }
  .expertise { color: var(--gold); }
  .proficiency-choice { border-block-start: 1px solid var(--border); padding-block-start: 8px; }
</style>
