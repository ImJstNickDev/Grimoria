<script lang="ts">
  import { noticeModes, type NoticePolicy } from './model';
  let { value = $bindable() }: { value: NoticePolicy } = $props();
</script>

<fieldset class="n-policy">
  <legend>Notifica</legend>
  <div class="n-fields">
    <label>
      Modalità<select bind:value={value.mode}>
        {#each Object.entries(noticeModes) as [key, label]}<option value={key}>{label}</option>{/each}
      </select>
    </label>
    {#if value.mode !== 'silent'}
      <label>Priorità<input type="number" min="0" max="100" step="1" bind:value={value.priority} /></label>
    {/if}
  </div>
  {#if value.mode !== 'silent'}
    <div class="n-actions">
      <label class="n-check"><input type="checkbox" bind:checked={value.dismissible} />Può chiudere</label><label
        class="n-check"
      >
        <input type="checkbox" bind:checked={value.deferrable} />Può rimandare
      </label>
    </div>
  {/if}
</fieldset>
