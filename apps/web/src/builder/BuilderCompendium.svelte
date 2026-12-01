<script lang="ts">
  import { onMount } from 'svelte';
  import CatalogBrowse from '../catalog/CatalogBrowse.svelte';
  import '../catalog/catalog.css';

  let {campaignId, revision, onClose}: {
    campaignId: string;
    revision: number;
    onClose: () => void;
  } = $props();
  const uid = $props.id();
  let dialog: HTMLDialogElement;

  onMount(() => dialog.showModal());
</script>

<dialog class="builder-dialog builder-compendium-dialog" aria-labelledby={uid} bind:this={dialog} onclose={onClose}>
  <div class="builder-dialog-heading">
    <h2 id={uid}>Compendium</h2>
    <button class="shell-button" type="button" onclick={() => dialog.close()}>Torna al Character Builder</button>
  </div>
  <CatalogBrowse {campaignId} {revision} />
</dialog>
