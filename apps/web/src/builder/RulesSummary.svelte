<script lang="ts">
  import { legacyLanguageRuleLabel } from '../catalog/legacy-labels';
  import { catalogName, referenceKey } from './api';
  import type { Ability, CatalogOption, EntryRef, Evaluation, SheetReference } from './api';
  import { abilityAbbreviations, abilityLabels, abilityMethods, diagnosticLabel, proficiencyLabel, resourceLabel } from './labels';

  let {evaluation, catalog = [], references = [], showIssues = true, showClassLevels = true, showHitPoints = true}: {
    evaluation: Evaluation | null | undefined;
    catalog?: readonly CatalogOption[];
    references?: readonly SheetReference[];
    showIssues?: boolean;
    showClassLevels?: boolean;
    showHitPoints?: boolean;
  } = $props();
  const abilities = Object.keys(abilityLabels) as Ability[];
  const statLabels = [
    ['hp.maximum', 'PF massimi'], ['armor.class', 'Classe Armatura'],
    ['movement.walk', 'Velocità'], ['proficiency.bonus', 'Bonus di competenza'],
  ] as const;
  const baseValues = $derived(evaluation?.stats?.values);
  const named = (ref: EntryRef) => catalogName(ref, catalog, references);
  const signed = (value: number) => value < 0 ? String(value) : `+${value}`;
  const hasArmor = $derived(evaluation?.armorClassPolicy?.appliedValue !== null);
</script>

{#if !evaluation}
  <p class="campaign-muted">I valori della scheda compaiono qui man mano che completi le scelte.</p>
{:else}
  {#if showIssues}
    <p class:campaign-feedback={evaluation.complete} class:campaign-muted={!evaluation.complete}>
      {evaluation.complete ? 'Scelte regolamentari complete.' : 'Ci sono ancora scelte da completare.'}
    </p>
    {#if evaluation.issues.length}
      <ul class="builder-issues">
        {#each evaluation.issues as issue}
          <li>{diagnosticLabel(issue)}</li>
        {/each}
      </ul>
    {/if}
  {/if}
  {#if showClassLevels && evaluation.classLevels.length}
    <ul class="builder-chips" aria-label="Livelli per classe">
      {#each evaluation.classLevels as row (referenceKey(row.class))}
        <li>{named(row.class)} <strong>{row.level}</strong></li>
      {/each}
    </ul>
  {/if}
  {#if evaluation.abilities}
    {@const assignment = evaluation.abilities}
    <p class="campaign-muted">{abilityMethods[assignment.method]}</p>
    <dl class="builder-abilities">
      {#each abilities as ability (ability)}
        {@const score = baseValues?.[`ability.${ability}`]?.value ?? assignment.scores[ability]}
        {@const modifier = baseValues?.[`ability.${ability}.modifier`]?.value}
        <div>
          <dt><abbr title={abilityLabels[ability]}>{abilityAbbreviations[ability]}</abbr></dt>
          <dd>{score > 0 ? score : '—'}</dd>
          {#if modifier != null}<dd class="campaign-muted">{signed(modifier)}</dd>{/if}
        </div>
      {/each}
    </dl>
  {/if}
  {#if baseValues}
    <dl class="builder-stats">
      {#each statLabels as [key, label] (key)}
        {@const stat = baseValues[key]}
        {#if stat && (key !== 'armor.class' || hasArmor) && (key !== 'hp.maximum' || showHitPoints)}
          <div>
            <dt>{label}</dt>
            <dd>{key === 'proficiency.bonus' ? signed(stat.value) : stat.value}{key === 'movement.walk' ? ' piedi' : ''}</dd>
            {#if stat.contributions.length || stat.overrideValue != null}
              <dd>
                <details>
                  <summary>Origine</summary>
                  <ul>
                    <li>Valore base {stat.base}</li>
                    {#each stat.contributions as contribution}
                      <li>{contribution.operation === 'add' ? signed(contribution.amount) : contribution.amount}
                        {#if contribution.description} · {contribution.description}{/if}
                        {#if contribution.source} · {named(contribution.source)}{/if}
                        {#if !contribution.applied} · Escluso dal calcolo{/if}
                      </li>
                    {/each}
                    {#if stat.overrideValue != null}<li>Correzione del Dungeon Master · {stat.overrideValue}</li>{/if}
                  </ul>
                </details>
              </dd>
            {/if}
          </div>
        {/if}
      {/each}
    </dl>
  {/if}
  {#if evaluation.appliedReplacements?.length}
    <details class="builder-details">
      <summary>Sostituzioni</summary>
      <ul class="builder-detail-list">
        {#each evaluation.appliedReplacements as replacement (replacement.id)}
          <li>
            <strong>{named(replacement.acquired)}</strong>
            <span class="campaign-muted">Sostituisce {named(replacement.removed)} · Livello {replacement.level}</span>
          </li>
        {/each}
      </ul>
    </details>
  {/if}
  {#if evaluation.stats?.proficiencies.length || evaluation.stats?.weaponMasteries?.length || evaluation.stats?.resources.length || evaluation.grants.some(grant => grant.benefit.kind === 'entry' || grant.benefit.kind === 'rule')}
    <details class="builder-details">
      <summary>Competenze, risorse e concessioni</summary>
      {#if evaluation.stats?.proficiencies.length}
        <h5>Competenze</h5>
        <ul class="builder-detail-list">
          {#each evaluation.stats.proficiencies as proficiency (proficiency.entry ? referenceKey(proficiency.entry) : proficiency.key)}
            <li><strong>{proficiency.entry ? named(proficiency.entry) : proficiencyLabel(proficiency.entry ? referenceKey(proficiency.entry) : proficiency.key)}</strong>
              <span class="campaign-muted">{proficiency.sources.map(named).join(' · ')}</span>
              {#if proficiency.expertiseSources?.length}
                <span class="campaign-muted">Maestria · {proficiency.expertiseSources.map(named).join(' · ')}</span>
              {/if}
            </li>
          {/each}
        </ul>
      {/if}
      {#if evaluation.stats?.weaponMasteries?.length}
        <h5>Maestria delle armi</h5>
        <ul class="builder-detail-list">
          {#each evaluation.stats.weaponMasteries as mastery (`${referenceKey(mastery.entry)}/${referenceKey(mastery.mastery)}`)}
            <li><strong>{named(mastery.entry)} · {named(mastery.mastery)}</strong>
              <span class="campaign-muted">{mastery.sources.map(named).join(' · ')}</span>
            </li>
          {/each}
        </ul>
      {/if}
      {#if evaluation.stats?.resources.length}
        <h5>Risorse</h5>
        <ul class="builder-detail-list">
          {#each evaluation.stats.resources as resource (resource.key)}
            <li><strong>{resource.entry ? named(resource.entry) : resourceLabel(resource)}</strong> · {resource.maximum}
              <span class="campaign-muted">{resource.sources.map(named).join(' · ')}</span>
            </li>
          {/each}
        </ul>
      {/if}
      {#if evaluation.grants.some(grant => grant.benefit.kind === 'entry' || grant.benefit.kind === 'rule')}
        <h5>Concessioni</h5>
        <ul class="builder-detail-list">
          {#each evaluation.grants as grant}
            {#if (grant.benefit.kind === 'entry' && grant.benefit.entry) || (grant.benefit.kind === 'rule' && grant.benefit.description)}
              <li><strong>{grant.benefit.entry ? named(grant.benefit.entry) : legacyLanguageRuleLabel(grant.benefit.description ?? '')}</strong>
                {#if grant.benefit.quantity && grant.benefit.quantity > 1} × {grant.benefit.quantity}{/if}
                <span class="campaign-muted">Livello {grant.level} · {named(grant.source)}</span>
                {#each grant.alsoGrantedBy ?? [] as origin}
                  <span class="campaign-muted">Livello {origin.level} · {named(origin.source)}</span>
                {/each}
              </li>
            {/if}
          {/each}
        </ul>
      {/if}
    </details>
  {/if}
{/if}
