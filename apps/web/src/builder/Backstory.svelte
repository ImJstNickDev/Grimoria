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
    font: var(--read-size)/var(--read-line-height) var(--reading);
  }

  .backstory > :global(:first-child) {
    margin-block-start: 0;
  }

  .backstory > :global(:last-child) {
    margin-block-end: 0;
  }

  .backstory :global(:is(h1, h2, h3, h4, h5, h6)) {
    margin-block: 1em .45em;
    font-family: var(--heading);
    font-weight: 400;
    line-height: 1.2;
  }

  .backstory :global(:is(h1, h2)) { font-size: 1.55rem; }
  .backstory :global(:is(h3, h4)) { font-size: 1.35rem; }
  .backstory :global(:is(h5, h6)) { font-size: 1.15rem; }

  .backstory :global(pre) {
    white-space: pre-wrap;
  }

  .backstory :global(blockquote) {
    margin-inline: 0;
    padding-inline-start: .8rem;
    border-inline-start: 2px solid var(--border);
  }
</style>
