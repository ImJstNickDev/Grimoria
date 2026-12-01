<script lang="ts">
  import type { Snippet } from 'svelte';

  let {titleId, heading = $bindable(), name, actions}: {
    titleId: string;
    heading?: HTMLHeadingElement;
    name?: string;
    actions: Snippet;
  } = $props();
</script>

<header class="builder-header">
  <div>
    <h1 id={titleId} tabindex="-1" bind:this={heading}>Character Builder</h1>
    {#if name}<p class="campaign-muted">{name}</p>{/if}
  </div>
  <div class="campaign-actions">{@render actions()}</div>
</header>
