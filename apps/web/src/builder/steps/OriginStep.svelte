<script lang="ts">
  import Icon from '../../ui/Icon.svelte';
  import { catalogName, referenceKey } from '../api';
  import type { CatalogDetail } from '../../catalog/api';
  import type { Ability, Benefit, ChoiceView, EntryRef, Grant } from '../api';
  import { backgroundAlternatives, backgroundTargetCategory, declaredBackgroundBenefits } from '../background-preview';
  import { equipmentChoice, wizardSteps } from '../draft-session';
  import { abilityLabels, diagnosticLabel } from '../labels';
  import { sameEntry, withOrigin } from '../origin-progression';
  import type { StepProps } from '../step-types';
  import ChoiceCards from './ChoiceCards.svelte';
  import ChoiceField from './ChoiceField.svelte';
  import { catalogCard, type CardGroup } from './choice-cards';
  import type { ChoiceEntryReader } from './choice-entry-reader';
  import EntryDetails from './EntryDetails.svelte';
  import OptionDescription from './OptionDescription.svelte';

  let {campaignId, catalogRevision, catalogLoading, catalogUnavailable, input, evaluation, options, disabled, pending, onChange, step}: StepProps & {
    step: 'species' | 'background';
  } = $props();
  const id = $props.id();
  const reference = $derived(input[step]);
  const entryKey = $derived(reference ? referenceKey(reference) : undefined);
  const awaitingLabel = $derived(evaluation?.references?.some(candidate => sameEntry(candidate, reference)) ?? false);
  const label = $derived(step === 'species' ? 'Specie' : 'Background');
  const catalogChoices = $derived(options.filter(entry => entry.kind === step).map(entry => ({
    entry, available: entry.selectable !== false && (step !== 'background' || entry.guidedSelectable !== false),
  })));
  const eligibilityProblem = $derived(!pending ? evaluation?.issues.find(issue => issue.code === 'guided_background_unavailable') : undefined);
  const cards = $derived(catalogChoices.filter(({entry, available}) => available || sameEntry(entry.reference, reference))
    .map(({entry, available}) => ({
      ...catalogCard(entry, available),
      problem: step === 'background' && !available && eligibilityProblem ? diagnosticLabel(eligibilityProblem) : undefined,
    })));
  const originChoices = $derived(!pending ? evaluation?.choices.filter(choice => sameEntry(choice.source, reference)) ?? [] : []);
  const sourceChoices = $derived(originChoices.filter(choice => choice.step === step && !equipmentChoice(choice, evaluation?.choices ?? [])));
  const choices = $derived(sourceChoices.filter(choice => !choice.lineage));
  const otherChoices = $derived(originChoices.filter(choice => !choice.lineage
    && (choice.step !== step || equipmentChoice(choice, evaluation?.choices ?? []))));
  const relatedEntries = $derived(sourceChoices.flatMap(choice => choice.options
    .flatMap(option => option.entry && evaluation?.retainedChoices[choice.id]?.includes(option.id) ? [option.entry] : [])));
  const targets = $derived(reference ? [reference, ...relatedEntries] : []);
  const grants = $derived(!pending ? (evaluation?.grants ?? []).filter(grant => targets.some(target => {
    return sameEntry(grant.source, target) || grant.alsoGrantedBy?.some(origin => sameEntry(origin.source, target));
  })) : []);
  const movement = $derived(!pending ? Object.entries(evaluation?.stats?.values ?? {})
    .filter(([key, stat]) => key.startsWith('movement.')
      && stat.contributions.some(contribution => targets.some(target => sameEntry(target, contribution.source)))) : []);
  const sizes = $derived(!pending ? evaluation?.speciesSizes ?? [] : []);
  const sourceAbilities = $derived(!pending && evaluation?.originAbilityPlan && sameEntry(evaluation.originAbilityPlan.source, reference)
    ? evaluation.originAbilityPlan.eligible.map(ability => abilityLabels[ability]) : []);
  const shop = $derived(!pending ? evaluation?.shop?.sources.find(item => sameEntry(item.source, reference)) : undefined);
  const categories = [
    {id: 'ability', name: 'Aumenti di caratteristica', icon: 'ability'},
    {id: 'feat', name: 'Talento', icon: 'feat'},
    {id: 'proficiency', name: 'Competenze e lingue', icon: 'proficiency'},
    {id: 'equipment', name: 'Dotazione', icon: 'equipment'},
    {id: 'associated', name: 'Scelte associate', icon: 'list'},
  ] as const;
  const backgroundCategories = $derived.by(() => {
    const evaluated = categories.map(category => ({
      ...category,
      grants: grants.filter(grant => category.id === grantCategory(grant.benefit)),
      choices: otherChoices.filter(choice => category.id === choiceCategory(choice)),
    }));
    return evaluated.filter(category => category.grants.length || category.choices.length
      || (category.id === 'ability' && sourceAbilities.length)
      || (category.id === 'equipment' && shop && (shop.items.length || Object.keys(shop.coins).length || shop.notes?.length)));
  });
  let openGrant = $state('');

  function choose(candidate: EntryRef | undefined) {
    if (!candidate || !catalogChoices.some(({entry, available}) => available && sameEntry(entry.reference, candidate))) return;
    openGrant = '';
    onChange(withOrigin(input, step, candidate, evaluation?.choices ?? []));
  }

  function grantCategory(benefit: Benefit) {
    const kind = benefit.entry?.entryId.split('.')[0];
    if (benefit.modifier?.stat.startsWith('ability.')) return 'ability';
    if (benefit.kind === 'proficiency' || benefit.kind === 'expertise') return 'proficiency';
    return backgroundTargetCategory(kind);
  }

  function choiceCategory(choice: ChoiceView) {
    if (choice.step === 'abilities') return 'ability';
    if (choice.step === 'proficiencies') return 'proficiency';
    if (equipmentChoice(choice, evaluation?.choices ?? [])) return 'equipment';
    if (choice.id.endsWith('/origin-feat') || (choice.options.length && choice.options.every(option => option.entry?.entryId.startsWith('feat.')))) return 'feat';
    return 'associated';
  }

  function benefitName(benefit: Benefit) {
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

  function destination(choice: ChoiceView) {
    return wizardSteps.find(item => item.id === (equipmentChoice(choice, evaluation?.choices ?? []) ? 'equipment' : choice.step))?.label;
  }

  const sizeLabels: Record<string, string> = {
    tiny: 'Minuscola', small: 'Piccola', medium: 'Media', large: 'Grande', huge: 'Enorme', gargantuan: 'Mastodontica',
  };
  const movementLabels: Record<string, string> = {
    walk: 'Camminare', climb: 'Scalare', swim: 'Nuotare', fly: 'Volare', burrow: 'Scavare',
  };
  const speciesSize = $derived(sizes.map(size => sizeLabels[size] ?? size).join(' o '));
  const speciesMovement = $derived(movement.map(([key, stat]) => {
    const mode = key.split('.')[1];
    const unit = stat.unit === 'feet' ? 'ft' : stat.unit;
    return {key, label: movementLabels[mode] ?? mode, distance: [stat.value, unit].filter(value => value != null).join(' ')};
  }));
  const selectedPreview = $derived(step === 'species' ? [
    ...speciesMovement.map(({label, distance}) => `${label} ${distance}`),
    ...grants.flatMap(({benefit}) => benefit.kind === 'entry' && benefit.entry ? [benefitName(benefit)] : []),
    speciesSize && `Taglia ${speciesSize}`,
  ].filter(Boolean) : [
    sourceAbilities.length ? `Aumenti di ${sourceAbilities.join(', ')}` : '',
    ...backgroundCategories.filter(category => category.id !== 'ability').map(category => category.name),
  ].filter(Boolean));
  const groups = $derived<CardGroup[]>([{id: step, label, bySource: true, selected: entryKey, cards: cards.map(card => ({
    ...card,
    preview: card.id === entryKey ? [...new Set(selectedPreview)].slice(0, 3).join(' · ') : undefined,
  }))}]);

  function summarizeOrigin(detail: CatalogDetail) {
    if (step === 'species') return undefined;
    const benefits = declaredBackgroundBenefits(detail);
    return [
      benefits.abilities.length ? `Aumenti di ${benefits.abilities.map(ability => abilityLabels[ability]).join(', ')}` : '',
      [...benefits.feat.granted].join(', ') || (benefits.feat.hasChoice ? 'Scelta di talento' : ''),
      [...benefits.proficiency.granted].join(', ') || (benefits.proficiency.hasChoice ? 'Scelta di competenze o lingue' : ''),
      benefits.equipment.hasChoice ? 'Dotazione con alternative' : benefits.equipment.granted.size ? 'Dotazione iniziale' : '',
    ].filter(Boolean).join(' · ');
  }
</script>

{#snippet grantDetails(grant: Grant, key: string)}
  {@const entry = grant.benefit.entry}
  {@const quantity = grant.benefit.quantity ?? grant.benefit.amount ?? 1}
  {#if entry}
    <details name={id + '-benefit'} open={openGrant === key} ontoggle={(event) => {
      if (event.currentTarget.open) openGrant = key;
      else if (openGrant === key) openGrant = '';
    }}>
      <summary>{benefitName(grant.benefit)}{#if quantity > 1} × {quantity}{/if}</summary>
      {#if openGrant === key}<EntryDetails {campaignId} {catalogRevision} reference={entry} showMetadata={false} showFacts={false} />{/if}
    </details>
  {:else}{benefitName(grant.benefit)}{/if}
{/snippet}

{#snippet deferred(choice: ChoiceView)}
  <li>
    <strong>{choice.label}</strong>
    <span class="campaign-muted">
      {(evaluation?.retainedChoices[choice.id]?.length ?? 0) >= choice.min ? 'Scelta completata' : choice.min ? 'Scelta richiesta' : 'Scelta facoltativa'}
      · {destination(choice)}
    </span>
  </li>
{/snippet}

{#snippet speciesTraits()}
  {#if speciesSize || speciesMovement.length}
    <ul class="builder-chips">
      {#if speciesSize}<li>Taglia · {speciesSize}</li>{/if}
      {#each speciesMovement as {key, label, distance} (key)}<li>{label} · {distance}</li>{/each}
    </ul>
  {/if}
  {#if grants.length}
    <ul class="builder-detail-list">
      {#each grants as grant, index (grantKey(grant, index))}
        <li>{@render grantDetails(grant, grantKey(grant, index))}</li>
      {/each}
    </ul>
  {/if}
  {#if otherChoices.length}
    <h3>Scelte nelle altre tappe</h3>
    <ul class="origin-deferred">
      {#each otherChoices as choice (choice.id)}{@render deferred(choice)}{/each}
    </ul>
  {/if}
{/snippet}

{#snippet selectedBackgroundBenefits()}
  {#if pending}
    <p class="campaign-muted" role="status">Aggiornamento dei benefici…</p>
  {:else if backgroundCategories.length}
    <ul class="origin-categories" aria-label="Benefici del background">
      {#each backgroundCategories as category (category.id)}
        <li>
          <h3><span><Icon name={category.icon} size={16} /></span>{category.name}</h3>
          {#if category.id === 'ability' && sourceAbilities.length}
            <p>{sourceAbilities.join(', ')}</p>
            <p class="campaign-muted">Distribuisci gli aumenti nella tappa Punteggi di caratteristica.</p>
          {/if}
          {#if category.id === 'equipment' && (category.grants.length || category.choices.length || shop)}
            <p>{category.choices.length ? 'Dotazione con alternative' : 'Dotazione disponibile'}</p>
            <p class="campaign-muted">Rami, quantità e monete nella tappa Equipaggiamento e acquisti.</p>
          {:else if category.grants.length}
            <ul class="origin-grants" aria-label="Benefici acquisiti">
              {#each category.grants as grant, index (grantKey(grant, index))}
                <li>{#if category.id === 'feat'}{@render grantDetails(grant, grantKey(grant, index))}{:else}
                  {benefitName(grant.benefit)}
                {/if}</li>
              {/each}
            </ul>
          {/if}
          {#if category.choices.length && (category.id !== 'ability' || !sourceAbilities.length)}
            <ul class="origin-deferred" aria-label="Scelte associate">
              {#each category.choices as choice (choice.id)}{@render deferred(choice)}{/each}
            </ul>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
{/snippet}

{#snippet declaredBackgroundDetail(reference: EntryRef, readDetails: ChoiceEntryReader['read'])}
  <EntryDetails {campaignId} {catalogRevision} {reference} {readDetails} showMetadata={false} showFacts={false} factsFirst>
    {#snippet children(detail)}
      {@const declared = declaredBackgroundBenefits(detail)}
      {@const shown = categories.filter(({id}) => id === 'ability' ? declared.abilities.length
        : declared[id].granted.size || declared[id].hasChoice)}
      {#if shown.length}
        <ul class="origin-categories" aria-label="Concessioni dichiarate">
          {#each shown as category (category.id)}
            <li>
              <h3><span><Icon name={category.icon} size={16} /></span>{category.name}</h3>
              {#if category.id === 'ability'}
                <p>{declared.abilities.map(ability => abilityLabels[ability]).join(', ')}</p>
              {:else if category.id === 'equipment'}
                <p class="campaign-muted">{declared.equipment.hasChoice
                  ? 'Rami, quantità e monete nella tappa Equipaggiamento e acquisti.'
                  : 'Dettagli nella tappa Equipaggiamento e acquisti.'}</p>
              {:else}
                {@const summary = declared[category.id]}
                {@const alternatives = backgroundAlternatives(summary)}
                {#if summary.granted.size}<p>{[...summary.granted].join(', ')}</p>{/if}
                {#if alternatives.visible.length}
                  <p class="campaign-muted">Alternative dichiarate · {alternatives.visible.join(', ')}</p>
                  {#if alternatives.more.length}
                    <details>
                      <summary>{alternatives.more.length === 1 ? '1 altra alternativa' : `${alternatives.more.length} altre alternative`}</summary>
                      <ul class="origin-grants">
                        {#each alternatives.more as name (name)}<li>{name}</li>{/each}
                      </ul>
                    </details>
                  {/if}
                {:else if summary.hasChoice && !summary.granted.size}
                  <p class="campaign-muted">Scelte nella tappa Competenze e lingue.</p>
                {/if}
              {/if}
            </li>
          {/each}
        </ul>
      {/if}
    {/snippet}
  </EntryDetails>
{/snippet}

<div class="builder-sections">
  <ChoiceCards {campaignId} {catalogRevision} {groups} {disabled} {catalogLoading} {catalogUnavailable} illustrated={step === 'species'}
    previewLinks={step === 'background'} summarize={summarizeOrigin} showGroupLabels={false} onChoose={(card) => choose(card.reference)}>
    {#snippet details(card, _group, readDetails)}
      {#if card.reference}
        {#if step === 'background'}
          {#if card.id === entryKey}{@render selectedBackgroundBenefits()}{/if}
        {:else if card.id === entryKey}
          {#if pending}<p class="campaign-muted" role="status">Aggiornamento dei tratti…</p>
          {:else}{@render speciesTraits()}{/if}
        {/if}
        {#if step === 'background' && card.id !== entryKey}
          {@render declaredBackgroundDetail(card.reference, readDetails)}
        {:else}
          <EntryDetails {campaignId} {catalogRevision} reference={card.reference} {readDetails} showMetadata={false} showFacts={false} />
        {/if}
      {/if}
    {/snippet}
  </ChoiceCards>

  {#if reference && !cards.some(card => card.id === entryKey) && !pending && !catalogLoading && !catalogUnavailable}
    <p class={awaitingLabel ? 'campaign-muted' : 'campaign-problem'} role="status">
      {awaitingLabel ? 'Caricamento della scelta salvata…' : 'La scelta precedente richiede una nuova selezione.'}
    </p>
  {/if}
  {#if step === 'species' && reference && cards.some(card => card.id === entryKey)}
    {#if pending}
      <p class="campaign-muted" role="status">Aggiornamento delle scelte della specie…</p>
    {:else if choices.length}
      <section class="builder-card" aria-label="Scelte della specie">
        <h3 class="builder-section-title">Scelte della specie</h3>
        {#each choices as choice (choice.id)}
          <ChoiceField {choice} {input} {onChange} {disabled} {pending}>
            {#snippet optionDetail(option)}
              {#if !grants.some(grant => sameEntry(grant.benefit.entry, option.entry))}
                <OptionDescription {campaignId} {catalogRevision} {option} />
              {/if}
            {/snippet}
          </ChoiceField>
        {/each}
      </section>
    {/if}
  {:else if step === 'background'}
    {#each choices as choice (choice.id)}
      <ChoiceField {choice} {input} {onChange} {disabled} {pending} />
    {/each}
  {/if}
</div>

<style>
  .origin-categories, .origin-grants, .origin-deferred { list-style: none; margin: 0; padding: 0; }
  .origin-categories > li { padding-block: .75rem; border-block-start: 1px solid var(--border); }
  .origin-categories > li:last-child { padding-block-end: 0; }
  .origin-categories h3 { display: flex; align-items: center; gap: .5rem; margin: 0 0 .25rem; font: 650 .93rem/1.35 var(--sans); }
  .origin-categories h3 span { display: grid; color: var(--gold); flex-shrink: 0; }
  .origin-grants li + li, .origin-deferred li + li { margin-block-start: .25rem; }
  .origin-deferred strong, .origin-deferred span { display: block; }
  .origin-deferred span { font-size: .85rem; }
  .origin-categories p { margin: 0 0 .25rem; }
  summary { display: list-item; padding-block: .5rem; min-height: 44px; color: var(--gold); cursor: pointer; }
</style>
