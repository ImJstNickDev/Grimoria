<script lang="ts">
  import Stats from '../../src/game/runtime/Stats.svelte';
  import { abilities, checkTotal, modifier, getStatChecks, proficiencyBonus, savingThrows } from './fixture';
  import type { HeaderMetric } from './header-sheet-metrics';
  let { multiclass = false, metrics, theme, oninspect }: {
    theme: 'light' | 'dark'; metrics: readonly HeaderMetric[]; multiclass?: boolean; oninspect: (title: string) => void;
  } = $props();
  const checks = $derived(getStatChecks(multiclass));
</script>
<Stats {theme} {metrics} {oninspect} abilities={abilities.map(ability => ({...ability, modifier: modifier(ability.score)}))}
  savingThrows={savingThrows.map(check => ({...check, value: checkTotal(check)}))}
  skills={checks.skills.map(check => ({...check, value: checkTotal(check)}))}
  proficiency={proficiencyBonus} passivePerception={checks.passivePerception} />
