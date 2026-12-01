<script lang="ts">
  import { equipmentChoice } from '../draft-session';
  import type { StepProps } from '../step-types';
  import ChoiceTree from './ChoiceTree.svelte';

  let {evaluation, ...props}: StepProps = $props();
  const evaluatedChoices = $derived(evaluation?.choices ?? []);
  const choices = $derived(evaluatedChoices.filter(choice => choice.step === 'options' && !equipmentChoice(choice, evaluatedChoices)));
</script>

{#if choices.length}
  <ChoiceTree {...props} {choices} groupBySource dialogDetails />
{:else if evaluation}
  <p class="campaign-muted">Le fonti scelte non prevedono opzioni in questa tappa.</p>
{/if}
