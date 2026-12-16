<script lang="ts" module>
  type RulesEdition = '2014' | '2024';
  export type ActionConcentration = { expectedConcentrationId: string | null; confirmReplacement: boolean; rounds: number; edition?: RulesEdition };
</script>

<script lang="ts">
  let { previous, required = false, onvalue }: {
    previous?: { id: string; name: string }; required?: boolean;
    onvalue: (value: ActionConcentration | null | undefined) => void;
  } = $props();
  let enabled = $state(false);
  let rounds = $state<number>();
  let edition = $state<RulesEdition | ''>('');
  let confirmReplacement = $state(false);
  const active = $derived(required || enabled);
  $effect(() => {
    onvalue(!active ? undefined : rounds && Number.isInteger(rounds) && rounds > 0 && rounds <= 4294967295 && (!previous || confirmReplacement)
      ? { rounds, expectedConcentrationId: previous?.id ?? null, confirmReplacement, edition: edition || undefined }
      : null);
  });
</script>

{#if !required}
  <label><input type="checkbox" bind:checked={enabled} /> Inizia a concentrarsi sulla capacità</label>
{/if}
{#if active}
  <label class="shell-field">Durata della concentrazione in round
    <input type="number" min="1" max="4294967295" step="1" bind:value={rounds} required />
  </label>
  <label class="shell-field">Edizione per i tiri di concentrazione
    <select bind:value={edition}>
      <option value="">Dalla fonte o dal manuale univoco</option>
      <option value="2014">2014</option>
      <option value="2024">2024</option>
    </select>
  </label>
  {#if previous}
    <label><input type="checkbox" bind:checked={confirmReplacement} required /> Sostituisci {previous.name}</label>
  {/if}
{/if}
