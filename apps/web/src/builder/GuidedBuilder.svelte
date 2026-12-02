<script lang="ts">
  import type { Snippet } from 'svelte';
  import { unretainedChoices, wizardIssues, type wizardNavigation } from './draft-session';
  import { wizardIssueLabels } from './labels';
  import RulesSummary from './RulesSummary.svelte';
  import type { StepProps, WizardStep } from './step-types';
  import AbilitiesStep from './steps/AbilitiesStep.svelte';
  import ClassStep from './steps/ClassStep.svelte';
  import EquipmentStep from './steps/EquipmentStep.svelte';
  import FeaturesStep from './steps/FeaturesStep.svelte';
  import HpStep from './steps/HpStep.svelte';
  import LevelStep from './steps/LevelStep.svelte';
  import LineageStep from './steps/LineageStep.svelte';
  import OptionsStep from './steps/OptionsStep.svelte';
  import OriginStep from './steps/OriginStep.svelte';
  import ProfileStep from './steps/ProfileStep.svelte';
  import ProficienciesStep from './steps/ProficienciesStep.svelte';
  import SpellsStep from './steps/SpellsStep.svelte';
  import SubclassStep from './steps/SubclassStep.svelte';

  let {
    campaignId, input, evaluation, options, disabled, pending, quantityPending, catalogRevision, catalogLoading, catalogUnavailable, onChange,
    step, navigation, targetLevel, multiclass, name, originReview, skippedStep, onStep, onTargetLevel, onMulticlass, onName,
    armor, overrides, feedback, save, activate, navigationDisabled, onProfileValidity,
  }: StepProps & {
    step: WizardStep;
    navigation: ReturnType<typeof wizardNavigation>;
    targetLevel: number;
    multiclass: boolean;
    name: string;
    originReview: boolean;
    skippedStep?: 'lineage' | 'subclass';
    onStep: (step: WizardStep) => void;
    onTargetLevel: (level: number) => void;
    onMulticlass: (active: boolean, build?: StepProps['input']) => void;
    onName: (name: string) => void;
    onProfileValidity?: (valid: boolean) => void;
    armor: Snippet;
    overrides: Snippet;
    feedback?: Snippet;
    save?: Snippet;
    activate?: Snippet;
    navigationDisabled: boolean;
    quantityPending?: boolean;
  } = $props();

  const uid = $props.id();
  let heading = $state<HTMLHeadingElement>();
  let footer = $state<HTMLElement>();
  let footerHeight = $state(0);
  let footerInFlow = $state(false);
  let focusedStep: WizardStep | undefined;
  const visited = $derived(navigation.steps);
  const {current, phase, previous, next} = $derived(navigation);
  const stepPending = $derived(pending && (!quantityPending || step === 'equipment'));
  const backDisabled = $derived(navigationDisabled || (stepPending && step === 'background'));
  const forwardDisabled = $derived(navigationDisabled || navigation.waiting);
  const common = $derived({
    campaignId, input, evaluation, options, disabled, catalogRevision, catalogLoading, catalogUnavailable, onChange,
    pending: stepPending,
  });
  const issues = $derived(wizardIssues(pending ? null : evaluation));
  const currentIssues = $derived(wizardIssueLabels(issues.get(step) ?? []));
  const toReview = $derived(!pending && evaluation ? unretainedChoices(input, evaluation) : []);
  const namedReviews = $derived([...new Set(toReview.flatMap(change => change.label ? [change.label] : []))]);
  const obsoleteCount = $derived(toReview.filter(change => !change.label).length);

  $effect(() => {
    if (focusedStep && focusedStep !== step) heading?.focus();
    focusedStep = step;
  });

  $effect(() => {
    const toolbar = footer;
    if (!toolbar) return;
    const viewport = window.visualViewport;
    const measure = () => {
      const height = toolbar.getBoundingClientRect().height;
      const visibleHeight = viewport?.height ?? window.innerHeight;
      // Pinching the page scales the visible height. The keyboard reduces the available screen space.
      const keyboardInset = window.innerHeight - visibleHeight * (viewport?.scale ?? 1);
      footerHeight = height;
      footerInFlow = keyboardInset >= 80 || visibleHeight < height * 3;
    };

    const observer = new ResizeObserver(measure);
    observer.observe(toolbar);
    window.addEventListener('resize', measure);
    viewport?.addEventListener('resize', measure);
    measure();
    return () => {
      observer.disconnect();
      window.removeEventListener('resize', measure);
      viewport?.removeEventListener('resize', measure);
    };
  });
</script>

<div class="guided-builder" style:--wizard-footer-space={footerInFlow ? '0px' : `${footerHeight}px`}>
  <header class="wizard-heading">
    <p id={uid + '-position'} class="campaign-muted">Passo {phase} di {visited.length}</p>
    <h2 id={uid + '-step'} tabindex="-1" aria-describedby={uid + '-position'} bind:this={heading}>{current.label}</h2>
    <progress max={visited.length} value={phase} aria-hidden="true"></progress>
  </header>

  <section class="wizard-body" aria-labelledby={uid + '-step'}>
    {#if originReview}
      <div class="wizard-review campaign-inline" role="status">
        <p>Gli aumenti d’origine di questa bozza sono cambiati. Controlla i punteggi e le scelte nella tappa Punteggi di caratteristica.</p>
      </div>
    {/if}
    {#if toReview.length}
      <div class="wizard-review campaign-inline" role="status">
        {#if namedReviews.length}<p>Scelte da rivedere: {namedReviews.join(', ')}.</p>{/if}
        {#if obsoleteCount === 1}<p>Una scelta precedente non si applica più al personaggio.</p>{/if}
        {#if obsoleteCount > 1}<p>{obsoleteCount} scelte precedenti non si applicano più al personaggio.</p>{/if}
      </div>
    {/if}

    {#if step === 'species' || step === 'background'}
      {#if step === 'species' && skippedStep === 'lineage'}
        <p class="campaign-feedback" role="status">La specie attuale non richiede la scelta di un lignaggio.</p>
      {/if}
      <OriginStep {...common} {step} />
    {:else if step === 'lineage'}
      <LineageStep {...common} />
    {:else if step === 'level'}
      <LevelStep {...common} {targetLevel} {onTargetLevel} />
    {:else if step === 'class'}
      {#if skippedStep === 'subclass'}
        <p class="campaign-feedback" role="status">La selezione di una sottoclasse non è più richiesta per i livelli attuali.</p>
      {/if}
      <ClassStep {...common} {targetLevel} {multiclass} {onMulticlass} />
    {:else if step === 'subclass'}
      <SubclassStep {...common} {targetLevel} />
    {:else if step === 'abilities'}
      <AbilitiesStep {...common} />
    {:else if step === 'features'}
      <FeaturesStep {...common} />
      {@render overrides()}
    {:else if step === 'proficiencies'}
      <ProficienciesStep {...common} />
    {:else if step === 'options'}
      <OptionsStep {...common} />
    {:else if step === 'hp'}
      <HpStep {...common} />
    {:else if step === 'spells'}
      <SpellsStep {...common} />
    {:else if step === 'equipment'}
      <EquipmentStep {...common} {quantityPending} />
      {@render armor()}
      {@render overrides()}
    {:else if step === 'profile'}
      <ProfileStep {...common} {name} {onName} onValidity={onProfileValidity} />
      {#if issues.size}
        <section class="builder-card wizard-checklist" aria-labelledby={uid + '-checklist'}>
          <h5 id={uid + '-checklist'}>Scelte da completare</h5>
          <ul>
            {#each visited as item (item.id)}
              {@const stepIssues = issues.get(item.id)}
              {#if stepIssues?.length}
                <li>
                  {#if item.id === step}
                    <strong>{item.label}</strong>
                  {:else}
                    <div class="campaign-actions">
                      <button type="button" disabled={navigationDisabled} onclick={() => onStep(item.id)}>Rivedi {item.label}</button>
                    </div>
                  {/if}
                  <ul class="builder-issues">
                    {#each wizardIssueLabels(stepIssues) as label (label)}
                      <li>{label}</li>
                    {/each}
                  </ul>
                </li>
              {/if}
            {/each}
          </ul>
        </section>
      {/if}
      {#if evaluation}
        <details class="builder-card builder-details">
          <summary>Riepilogo del personaggio</summary>
          {#if !pending}<RulesSummary {evaluation} catalog={options} showIssues={false} />{/if}
        </details>
      {/if}
    {/if}
    {#if next && currentIssues.length}
      <ul class="builder-issues" aria-label="Controlli della tappa">
        {#each currentIssues as label (label)}<li>{label}</li>{/each}
      </ul>
    {/if}
    {@render feedback?.()}
  </section>

  <footer class="builder-footer wizard-footer" class:footer-in-flow={footerInFlow} bind:this={footer}>
    <nav aria-label="Navigazione della creazione guidata" class="campaign-actions wizard-actions">
      <button type="button" disabled={!previous || backDisabled} onclick={() => { if (previous) onStep(previous.id); }}>
        <span aria-hidden="true">←</span> Indietro
      </button>
      <div class="campaign-actions wizard-forward">
        {@render save?.()}
        {#if next}
          <button type="button" class="campaign-primary" disabled={forwardDisabled} onclick={() => onStep(next.id)}>
            Avanti <span aria-hidden="true">→</span>
          </button>
        {:else}
          {@render activate?.()}
        {/if}
      </div>
    </nav>
  </footer>
</div>

<style>
  .guided-builder {
    display: grid;
    gap: clamp(.85rem, 3vw, 1.4rem);
    min-width: 0;
  }

  .wizard-heading {
    display: grid;
    gap: .35rem;
  }

  .wizard-heading p {
    margin: 0;
    font-size: .85rem;
    font-variant-numeric: tabular-nums;
  }

  .wizard-heading h2 {
    margin: 0;
    font: clamp(2rem, 5vw, 3.25rem)/1.07 var(--heading);
    overflow-wrap: anywhere;
    scroll-margin-block-start: 1rem;
  }

  .wizard-heading progress {
    width: 100%;
    height: .3rem;
    margin-block-start: .45rem;
    border: 0;
    border-radius: 1rem;
    overflow: hidden;
    background: var(--raised);
    color: var(--gold);
    accent-color: var(--gold);
  }

  progress::-webkit-progress-bar { background: var(--raised); }
  progress::-webkit-progress-value { background: var(--gold); }
  progress::-moz-progress-bar { background: var(--gold); }

  .wizard-body {
    display: grid;
    align-content: start;
    gap: 1rem;
    min-width: 0;
    min-height: 7rem;
  }

  .wizard-review p {
    margin: 0;
  }

  .wizard-review p + p {
    margin-block-start: .3rem;
  }

  .wizard-checklist > ul {
    display: grid;
    gap: .55rem;
    margin: .6rem 0 0;
    padding: 0;
    list-style: none;
  }

  .wizard-checklist .builder-issues,
  .wizard-body > .builder-issues {
    margin-block-end: 0;
  }

  .wizard-actions {
    align-items: flex-start;
    justify-content: space-between;
  }

  .wizard-forward {
    flex: 1;
    justify-content: end;
    min-width: 0;
  }

  .wizard-actions :global(button) {
    min-height: 2.75rem;
  }

  .wizard-actions button span {
    display: inline-block;
    margin-inline: .12rem;
  }
</style>
