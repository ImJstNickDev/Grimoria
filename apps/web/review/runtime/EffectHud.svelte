<script lang="ts">
  import EffectHud from '../../src/game/runtime/EffectHud.svelte';
  import { getReviewEffects, type EffectMode } from './effects-fixture';
  let { open, mode, combat, concentrationEnded = false, onclose, restoreFocus = () => true }: {
    open: boolean; mode: EffectMode; combat: boolean; concentrationEnded?: boolean;
    onclose: () => void; restoreFocus?: () => boolean;
  } = $props();
</script>
<EffectHud {open} {combat} {onclose} {restoreFocus} effects={getReviewEffects(mode, concentrationEnded)} />
