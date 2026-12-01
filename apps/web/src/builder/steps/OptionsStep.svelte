<script lang="ts">
  import type { StepProps } from '../step-types';
  import ChoiceTree from './ChoiceTree.svelte';

  let {evaluation, ...props}: StepProps = $props();
  const choices = $derived(evaluation?.choices.filter(choice => choice.step === 'options' || choice.equipment) ?? []);
</script>

{#if choices.length}
  <ChoiceTree {...props} {choices} />
{:else if evaluation}
  <p class="campaign-muted">Le fonti scelte non prevedono opzioni in questa tappa.</p>
{/if}
