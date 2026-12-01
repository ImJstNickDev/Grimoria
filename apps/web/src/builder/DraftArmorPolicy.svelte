<script lang="ts">
  import type { DraftPolicy, Evaluation } from './api';
  import './dm-controls.css';

  let {policy, evaluation, disabled, pending = false, onChange}: {
    policy: DraftPolicy;
    evaluation: Evaluation | null;
    disabled: boolean;
    pending?: boolean;
    onChange: (policy: DraftPolicy) => void;
  } = $props();

  const armor = $derived(evaluation?.armorClassPolicy);
</script>

{#if armor}
  <section class="campaign-panel dm-controls" aria-labelledby="draft-armor-heading">
    <h3 id="draft-armor-heading">Classe Armatura</h3>
    <p class="campaign-muted">{armor.rule}</p>
    {#if armor.mode === 'automatic'}
      {#if armor.appliedValue !== null && !pending}
        <p><strong>{armor.appliedValue}</strong> · {armor.corrected ? 'Corretta dal Dungeon Master' : 'Calcolata dal Builder'}</p>
      {/if}
    {:else}
      <div class="campaign-form dm-editor">
        {#if armor.mode === 'assisted' && armor.suggestedValue !== null}
          <label class="dm-check">
            <input type="checkbox" checked={policy.acceptArmorClassSuggestion ?? false} disabled={disabled || pending}
              onchange={(event) => onChange({...policy, acceptArmorClassSuggestion: event.currentTarget.checked})} />
            <span>Usa il valore proposto dal Builder ({armor.suggestedValue})</span>
          </label>
        {/if}
        {#if armor.mode === 'manual'}
          <label for="draft-armor-value">Valore concordato al tavolo</label>
          <input id="draft-armor-value" type="number" step="1" min="-2147483648" max="2147483647"
            value={policy.armorClass ?? undefined} {disabled}
            oninput={(event) => {
              const value = event.currentTarget.valueAsNumber;
              onChange({...policy, armorClass: Number.isInteger(value) ? value : null});
            }} />
        {/if}
      </div>
    {/if}
  </section>
{/if}
