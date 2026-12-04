<script lang="ts">
  import LifeState from '../../src/game/runtime/LifeState.svelte';
  let { status = 'down', successes = 2, failures = 1, oninspect, heading = $bindable() }: {
    status?: 'down' | 'stable' | 'pending'; successes?: number; failures?: number;
    oninspect: (title: string) => void; heading?: HTMLHeadingElement;
  } = $props();
</script>
<LifeState {status} {successes} {failures} {oninspect} bind:heading />
