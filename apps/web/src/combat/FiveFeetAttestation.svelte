<script lang="ts">
  let { value = $bindable() }: { value?: boolean } = $props();
</script>

<label class="shell-field">Distanza al momento del contatto o del colpo
  <select required bind:value>
    <option value={undefined}>Indica la distanza</option>
    <option value={true}>Entro 1,5 m (5 piedi)</option>
    <option value={false}>Oltre 1,5 m (5 piedi)</option>
  </select>
</label>
