<script lang="ts">
  import { catalogName, referenceKey } from '../api';
  import type { Ability, Benefit, ChoiceBenefit, Grant } from '../api';
  import { abilityLabels } from '../labels';
  import { sameEntry, withOrigin } from '../origin-progression';
  import type { StepProps } from '../step-types';
  import ChoiceField from './ChoiceField.svelte';
  import EntryDetails from './EntryDetails.svelte';
  import OptionDescription from './OptionDescription.svelte';

  let {campaignId, catalogRevision, input, evaluation, options, disabled, pending, onChange, step}: StepProps & {
    step: 'species' | 'background';
  } = $props();
  const id = $props.id();
  const available = $derived(options.filter(entry => entry.kind === step && entry.selectable !== false));
  const reference = $derived(input[step]);
  const entryKey = $derived(reference ? referenceKey(reference) : '');
  const label = $derived(step === 'species' ? 'Specie' : 'Background');
  const choices = $derived(evaluation?.choices.filter(choice => choice.step === step && sameEntry(choice.source, reference)) ?? []);
  const otherChoices = $derived(evaluation?.choices.filter(choice => choice.step !== step && sameEntry(choice.source, reference)) ?? []);
  const lineage = $derived(choices.flatMap(choice => choice.options
    .filter(option => option.entry && (input.choices[choice.id] ?? []).includes(option.id))
    .flatMap(option => option.entry ? [option.entry] : [])));
  const targets = $derived(reference ? [reference, ...lineage] : []);
  const grants = $derived((evaluation?.grants ?? []).filter(grant => targets.some(target => {
    return sameEntry(grant.source, target) || grant.alsoGrantedBy?.some(origin => sameEntry(origin.source, target));
  })));
  let openGrant = $state('');

  function choose(key: string) {
    const selected = available.find(option => referenceKey(option.reference) === key)?.reference;
    onChange(withOrigin(input, step, selected, evaluation?.choices ?? []));
  }

  function benefitName(benefit: Benefit | ChoiceBenefit) {
    if ('name' in benefit && benefit.name) return benefit.name;
    if (benefit.entry) return catalogName(benefit.entry, options);
    if (benefit.kind === 'modifier') {
      const modifier = benefit.modifier;
      if (modifier?.stat.startsWith('ability.')) {
        const ability = modifier.stat.slice('ability.'.length) as Ability;
        if (abilityLabels[ability]) return `${abilityLabels[ability]} ${modifier.value > 0 ? '+' : ''}${modifier.value}`;
      }
      return 'Modificatore';
    }
    return benefit.description ?? 'Beneficio';
  }

  function grantKey(grant: Grant, index: number) {
    return `${referenceKey(grant.source)}/${grant.level}/${index}`;
  }
</script>

<div class="builder-sections">
  <div class="campaign-form">
    <label for={id}>{label}</label>
    <select {id} value={entryKey} {disabled} onchange={(event) => choose(event.currentTarget.value)}>
      <option value="">{available.length ? `Scegli ${step === 'species' ? 'una specie' : 'un background'}` : 'Nessuna opzione nei manuali attivi'}</option>
      {#if entryKey && !available.some(entry => sameEntry(entry.reference, reference))}
        <option value={entryKey} disabled>{reference ? catalogName(reference, options) : 'Scelta precedente non disponibile'}</option>
      {/if}
      {#each available as entry (referenceKey(entry.reference))}
        <option value={referenceKey(entry.reference)}>{entry.name} · {entry.sourceName} ({entry.edition})</option>
      {/each}
    </select>
  </div>

  {#if reference}
    {#each choices as choice (choice.id)}
      <ChoiceField {choice} {input} {onChange} {disabled} {pending}>
        {#snippet optionDetail(option)}
          <OptionDescription {campaignId} {catalogRevision} {option} />
        {/snippet}
      </ChoiceField>
    {/each}
    {#if !pending && (grants.length || otherChoices.length)}
      <section class="builder-card" aria-label="Benefici e scelte associate">
        <h4>{step === 'species' ? 'Tratti e benefici' : 'Benefici del background'}</h4>
        {#if grants.length}
          <ul class="builder-detail-list">
            {#each grants as grant, index (grantKey(grant, index))}
              {@const key = grantKey(grant, index)}
              {@const entry = grant.benefit.entry}
              <li>
                {#if entry}
                  <details name={id + '-benefit'} ontoggle={(event) => {
                    if (event.currentTarget.open) openGrant = key;
                    else if (openGrant === key) openGrant = '';
                  }}>
                    <summary>{benefitName(grant.benefit)}{#if (grant.benefit.quantity ?? 1) > 1} × {grant.benefit.quantity}{/if}</summary>
                    {#if openGrant === key}<EntryDetails {campaignId} {catalogRevision} reference={entry} />{/if}
                  </details>
                {:else}
                  {benefitName(grant.benefit)}
                {/if}
              </li>
            {/each}
          </ul>
        {/if}
        {#if otherChoices.length}
          <p class="campaign-muted">Scelte previste nelle tappe successive</p>
          <ul class="builder-chips">
            {#each otherChoices as choice (choice.id)}
              <li>{choice.label}{#if choice.equipment || choice.step === 'abilities'}
                <ul class="origin-alternatives">
                  {#each choice.options as option (option.id)}
                    <li>{option.name}{#if option.benefits?.length} · {option.benefits.map(benefit => {
                      const quantity = benefit.quantity ?? 1;
                      return `${benefitName(benefit)}${quantity > 1 ? ` × ${quantity}` : ''}`;
                    }).join(', ')}{/if}</li>
                  {/each}
                </ul>
              {/if}</li>
            {/each}
          </ul>
        {/if}
      </section>
    {/if}
    {#key entryKey}
      <EntryDetails {campaignId} {catalogRevision} {reference} compact />
    {/key}
  {/if}
</div>

<style>
  summary { color: var(--gold); cursor: pointer; }
  .origin-alternatives { margin-block: .2rem; padding-inline-start: 1.1rem; }
  .origin-alternatives li { padding: .2rem 0; }
</style>
