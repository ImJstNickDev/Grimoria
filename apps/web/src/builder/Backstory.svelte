<script lang="ts">
  import { renderBackstory } from './profile-markdown';

  let {value}: {value: string} = $props();
  const html = $derived(renderBackstory(value));
</script>

<div class="backstory">
  {@html html}
</div>

<style>
  .backstory {
    display: flow-root;
    min-width: 0;
    overflow-wrap: anywhere;
    line-height: 1.55;
  }

  .backstory > :global(:first-child) {
    margin-block-start: 0;
  }

  .backstory > :global(:last-child) {
    margin-block-end: 0;
  }

  .backstory :global(pre) {
    white-space: pre-wrap;
  }

  .backstory :global(blockquote) {
    margin-inline: 0;
    padding-inline-start: .8rem;
    border-inline-start: 2px solid var(--border);
  }
</style>
