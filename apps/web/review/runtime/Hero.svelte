<script lang="ts">
  import Hero from '../../src/game/runtime/Hero.svelte';
  import { capabilityPools, classSummary, poolBalance } from './capabilities';
  import type { HeaderMetric } from './header-sheet-metrics';
  let { compact = false, down = false, inspired = true, hp, temp, onhealth, oninspect, onprofile,
    metrics, multiclass = false, characterName = 'Iria Valcorvo', balances = {}, canInspectHitDice = true,
  }: {
    compact?: boolean; down?: boolean; inspired?: boolean; hp?: number; temp?: number;
    onhealth: () => void; oninspect: (title: string) => void; onprofile: () => void;
    metrics: readonly HeaderMetric[]; multiclass?: boolean; characterName?: string;
    balances?: Record<string, number>; canInspectHitDice?: boolean;
  } = $props();
  const dice = $derived(capabilityPools(multiclass).flatMap(pool => pool.kind === 'die' && pool.faces
    ? [{ id: pool.name, name: pool.name, faces: pool.faces, current: poolBalance(pool, balances), maximum: pool.max }]
    : []));
</script>
<Hero {compact} {down} {inspired} hp={hp ?? (down ? 0 : 38)} temp={temp ?? (down ? 0 : 5)} maximum={45}
  {onhealth} {oninspect} {onprofile} {metrics} {characterName} hitDice={dice} {canInspectHitDice}
  metadata={['Elfa alta', multiclass ? `${classSummary(true)} · Circolo della Luna` : 'Druida del Circolo della Luna', 'Livello 5']} />
