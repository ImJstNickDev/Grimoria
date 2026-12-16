<script lang="ts">
  import { untrack, type Snippet } from 'svelte';
  import { latestRequest } from '../campaigns/view';
  import { hitPointError } from '../game/hp-api';
  import { damageProvenance, damageTypes, hpInteger, maxHitPoints, prepareHitPointOperation, previewMatches } from '../game/hp-model';
  import type { DamageCommand, DamageContextFields, DamageProvenance, HitPointPreview, HitPointView, PreparedOperation } from '../game/hp-model';
  import CompanionDialog from '../game/runtime/CompanionDialog.svelte';
  import NumberKeypad from '../game/runtime/NumberKeypad.svelte';
  import DamageAttestations from '../game/runtime/DamageAttestations.svelte';
  import FiveFeetAttestation from './FiveFeetAttestation.svelte';
  import type { CreatureActionDamage } from './model';

  let { entry, name, snapshot, damageContext, needsDistance = false, busy, problem, recovery, preview, submit, onclose }: {
    entry: CreatureActionDamage; name: string; snapshot: HitPointView; busy: boolean; problem: string; recovery: Snippet;
    damageContext?: DamageContextFields;
    needsDistance?: boolean;
    preview: (operation: PreparedOperation, signal: AbortSignal) => Promise<HitPointPreview>;
    submit: (operation: PreparedOperation, resultId: string, withinFiveFeet?: boolean) => Promise<void>;
    onclose: () => void;
  } = $props();

  let override = $state(untrack(() => snapshot.mode === 'manual'));
  let final = $state<(number | undefined)[]>([]);
  let attestations = $state<DamageProvenance>({});
  let checking = $state(false);
  let withinFiveFeet = $state<boolean>();
  const distanceNeeded = $derived(needsDistance && entry.attackMode === 'melee' && entry.withinFiveFeet == null);
  let previewProblem = $state('');
  let result = $state.raw<{input: PreparedOperation; reply: HitPointPreview}>();
  const previews = latestRequest();
  const rangedWeaponShield = $derived(snapshot.rangedWeaponShields?.[0]);
  const operation = $derived.by((): DamageCommand | null => {
    const overrideFinal = override
      ? entry.damage.map((_, index) => final[index]).filter(amount => hpInteger(amount))
      : undefined;
    if (overrideFinal && overrideFinal.length !== entry.damage.length) return null;
    return { kind: 'damage', basis: 'original', parts: entry.damage, critical: entry.critical,
      overrideFinal, provenance: override ? { attackSource: entry.attackSource }
        : damageProvenance(attestations, damageContext, entry.attackSource, rangedWeaponShield) };
  });
  const reply = $derived(result && previewMatches(result.input, snapshot, operation) ? result.reply : undefined);

  $effect(() => {
    const draft = operation;
    previewProblem = '';
    if (!draft) { checking = false; return; }
    const input = prepareHitPointOperation(snapshot, draft);
    const request = previews.begin();
    checking = true;
    const timer = window.setTimeout(async () => {
      try {
        const response = await preview(input, request.signal);
        if (request.current() && response.revision === input.revision) result = {input, reply: response};
      } catch (error) {
        if (request.current()) previewProblem = hitPointError(error, 'Impossibile calcolare il risultato.');
      } finally {
        if (request.current()) checking = false;
      }
    }, 140);
    return () => { window.clearTimeout(timer); previews.cancel(); };
  });

  async function apply(event: SubmitEvent) {
    event.preventDefault();
    if (!result || !reply?.resolution || !operation || busy || checking || (distanceNeeded && withinFiveFeet === undefined)) return;
    await submit({ ...result.input, operation: { ...operation, confirmAssisted: reply.requiresConfirmation } }, entry.id, distanceNeeded ? withinFiveFeet : undefined);
  }
</script>

<CompanionDialog title="Applica il danno della capacità" {busy} {onclose}>
  <p>{name}</p>
  {@render recovery()}
  <form class="cb-form" onsubmit={apply}>
    {#each entry.damage as part, index (part.type)}
      <p>{damageTypes[part.type]} · {part.amount} danni originali</p>
      {#if override}
        <NumberKeypad label={`Danno finale · ${damageTypes[part.type]}`} min={0} max={maxHitPoints} value={final[index]}
          onchange={value => final[index] = value} />
      {/if}
    {/each}
    {#if !override && snapshot.capabilities.overrideDamage}
      <DamageAttestations bind:value={attestations} {damageContext} fixedSource={entry.attackSource} shield={rangedWeaponShield} />
    {/if}
    {#if snapshot.capabilities.overrideDamage && snapshot.mode !== 'manual'}
      <label><input type="checkbox" bind:checked={override} /> Usa i valori finali stabiliti al tavolo</label>
    {/if}
    {#if distanceNeeded}<FiveFeetAttestation bind:value={withinFiveFeet} />{/if}
    {#if reply?.resolution}
      <p>PF {reply.resolution.before.current} → {reply.resolution.after.current} · Danno {reply.resolution.totalDamage}</p>
      {#if reply.phase}<p>{reply.phase.name} · {reply.phase.restoredHp} PF</p>{/if}
    {/if}
    {#if previewProblem || problem}<p class="shell-alert" role="alert">{problem || previewProblem}</p>{/if}
    <button class="shell-button shell-primary" disabled={busy || checking || !reply?.resolution || (distanceNeeded && withinFiveFeet === undefined)}>Applica danno</button>
  </form>
</CompanionDialog>
