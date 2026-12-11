<script lang="ts">
  import { attackSourceKeys, attackSources, targetLightKeys, targetLightLabels, visibleDamageAttestations } from '../hp-model';
  import type { AttackSource, DamageContextFields, DamageProvenance, HitPointView, TargetLight } from '../hp-model';

  let { value = $bindable({}), damageContext, fixedSource, shield, onSourceChanged }: {
    value?: DamageProvenance;
    damageContext?: DamageContextFields;
    fixedSource?: AttackSource;
    shield?: NonNullable<HitPointView['rangedWeaponShields']>[number];
    onSourceChanged?: (source: AttackSource | undefined) => void;
  } = $props();

  const source = $derived(fixedSource ?? value.attackSource);
  const fields = $derived(visibleDamageAttestations(source, damageContext));

  function changeSource(event: Event & {currentTarget: HTMLSelectElement}) {
    const attackSource = (event.currentTarget.value || undefined) as AttackSource | undefined;
    value = { attackSource, targetLight: value.targetLight };
    onSourceChanged?.(attackSource);
  }

  function changeShield(event: Event & {currentTarget: HTMLSelectElement}) {
    const selected = event.currentTarget.value;
    value = { ...value, heldShield: shield && selected
      ? { itemId: shield.itemId, itemRevision: shield.itemRevision, held: selected === 'true' } : undefined };
  }
</script>

{#snippet options()}
  <option value="">Non verificato al tavolo</option>
  <option value="true">Sì</option>
  <option value="false">No</option>
{/snippet}

{#snippet toggle(field: 'magical' | 'silvered' | 'adamantine', label: string)}
  <label class="choice">{label}
    <select value={value[field] === undefined ? '' : String(value[field])} onchange={event => {
      const selected = event.currentTarget.value;
      value = { ...value, [field]: selected ? selected === 'true' : undefined };
    }}>
      {@render options()}
    </select>
  </label>
{/snippet}

{#if fixedSource}
  <p class="choice">{attackSources[fixedSource]}</p>
{:else}
  <label class="choice">Fonte del danno
    <select value={source ?? ''} onchange={changeSource}>
      <option value="">Non verificata al tavolo</option>
      {#each attackSourceKeys as key (key)}<option value={key}>{attackSources[key]}</option>{/each}
    </select>
  </label>
{/if}
{#if fields.magical}{@render toggle('magical', 'Danno magico')}{/if}
{#if fields.silvered}{@render toggle('silvered', 'Fonte argentata')}{/if}
{#if fields.adamantine}{@render toggle('adamantine', 'Fonte di adamantio')}{/if}
{#if fields.targetLight}
  <label class="choice">Luce sul bersaglio
    <select value={value.targetLight ?? ''} onchange={event => {
      value = { ...value, targetLight: (event.currentTarget.value || undefined) as TargetLight | undefined };
    }}>
      <option value="">Non verificata al tavolo</option>
      {#each targetLightKeys as light (light)}<option value={light}>{targetLightLabels[light]}</option>{/each}
    </select>
  </label>
{/if}
{#if source === 'rangedWeapon' && shield}
  <label class="choice">{shield.name} impugnato
    <select value={value.heldShield?.itemId === shield.itemId && value.heldShield.itemRevision === shield.itemRevision
      ? String(value.heldShield.held) : ''} onchange={changeShield}>
      {@render options()}
    </select>
  </label>
{/if}

<style>
  .choice { display: inline-flex; align-items: center; gap: var(--space-1); min-height: var(--control-min); margin-inline-end: var(--space-3); }
</style>
