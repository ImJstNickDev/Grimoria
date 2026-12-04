<script lang="ts">
  import { campaignError, campaignPath } from '../campaigns/api';
  import { newCommandId } from '../game/command';
  import { staleHitPoints, uncertainHitPointResult } from '../game/hp-api';
  import { sameHitPointContext } from '../game/hp-model';
  import type { HitPointContext } from '../game/hp-model';
  import type { RuntimeView } from '../game/runtime-api';
  import { api } from '../ui/api';
  import { hitDiceTypes } from './transcription';
  import type { HitDie } from './transcription';

  let { campaignId, characterId, revision, level, runtime, onUpdate }: {
    campaignId: string;
    characterId: string;
    revision: number;
    level: number;
    runtime: RuntimeView;
    onUpdate: () => void;
  } = $props();

  type Balance = { current?: number; maximum?: number };
  let captured = $state<HitPointContext>();
  let draft = $state<Partial<Record<HitDie, Balance>>>({});
  let busy = $state(false);
  let error = $state('');
  const stored = $derived(Object.fromEntries(
    runtime.resources.filter(row => row.kind === 'hitDie').map(row => [row.name, row]),
  ));
  const total = $derived(hitDiceTypes.reduce((sum, die) =>
    sum + (draft[die]?.maximum ?? stored[die]?.maximum ?? 0), 0));
  const exceeds = $derived(total > level);
  const stale = $derived(captured !== undefined && (revision !== captured.revision || !sameHitPointContext(captured, runtime)));

  function start() {
    draft = {};
    error = '';
    captured = {revision: runtime.revision, sessionId: runtime.sessionId, membershipEpoch: runtime.membershipEpoch};
  }

  function enable(die: HitDie, enabled: boolean) {
    if (!enabled) {
      delete draft[die];
      return;
    }
    const balance = stored[die];
    draft[die] = balance ? {current: balance.current, maximum: balance.maximum} : {};
  }

  function change(die: HitDie, field: keyof Balance, value: number) {
    draft[die] = { ...draft[die], [field]: Number.isFinite(value) ? value : undefined };
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!captured || busy || exceeds || stale) return;
    const dice = hitDiceTypes.flatMap(die => {
      const row = draft[die];
      return row ? [{die, ...row}] : [];
    });
    if (!dice.length || dice.some(row => row.current === undefined || row.maximum === undefined)) return;
    const path = `${campaignPath(campaignId)}/characters/${encodeURIComponent(characterId)}/transcription/hit-dice`;
    const body = {
      protocolVersion: 1, commandId: newCommandId(), dice, expectedRevision: captured.revision,
      expectedSessionId: captured.sessionId, expectedMembershipEpoch: captured.membershipEpoch,
    };
    busy = true;
    error = '';
    try {
      try {
        await api(path, {method: 'POST', body});
      } catch (problem) {
        if (!uncertainHitPointResult(problem)) throw problem;
        await api(path, {method: 'POST', body});
      }
      captured = undefined;
      onUpdate();
    } catch (problem) {
      error = campaignError(problem, 'Impossibile registrare i dadi vita.');
      if (staleHitPoints(problem)) {
        onUpdate();
      }
    } finally {
      busy = false;
    }
  }
</script>

{#if captured}
  <form class="dice-editor" onsubmit={submit} aria-busy={busy}
    data-builder-dirty={Object.keys(draft).length ? '' : undefined}
    data-builder-writing={busy ? '' : undefined} data-pwa-update-blocked={busy ? '' : undefined}>
    <fieldset disabled={busy || stale}>
      <legend>Registra i dadi vita trascritti</legend>
      {#each hitDiceTypes as die}
        <div class="die-row">
          <label>
            <input type="checkbox" checked={!!draft[die]} onchange={event => enable(die, event.currentTarget.checked)} />
            {die}
          </label>
          {#if draft[die]}
            <label class="shell-field">
              Massimi {die}
              <input type="number" min="1" max={level} required value={draft[die]?.maximum}
                oninput={event => change(die, 'maximum', event.currentTarget.valueAsNumber)} />
            </label>
            <label class="shell-field">
              Disponibili {die}
              <input type="number" min="0" max={draft[die]?.maximum} required value={draft[die]?.current}
                oninput={event => change(die, 'current', event.currentTarget.valueAsNumber)} />
            </label>
          {:else if stored[die]}
            <span>{stored[die].current} / {stored[die].maximum} registrati</span>
          {/if}
        </div>
      {/each}
    </fieldset>
    {#if stale}<p role="alert">La scheda è stata aggiornata. Riapri la registrazione dei dadi vita.</p>{/if}
    {#if exceeds}<p role="alert">Il totale dei dadi vita massimi supera il livello del personaggio.</p>{/if}
    {#if error}<p role="alert">{error}</p>{/if}
    <div class="actions">
      <button class="shell-button shell-plain" type="button" disabled={busy} onclick={() => { captured = undefined; }}>Annulla</button>
      <button class="shell-button shell-primary" disabled={busy || exceeds || !Object.keys(draft).length || stale}>Registra dadi vita</button>
    </div>
  </form>
{:else}
  <button class="shell-button shell-plain" type="button" disabled={revision !== runtime.revision} onclick={start}>Registra dadi vita trascritti</button>
{/if}

<style>
  .dice-editor { display: grid; gap: var(--space-3); }
  fieldset { display: grid; gap: var(--space-3); border: 0; padding: 0; margin: 0; }
  legend { margin-block-end: var(--space-2); }
  .die-row { display: flex; flex-wrap: wrap; align-items: flex-end; gap: var(--space-3); }
  .die-row > label:first-child { align-self: center; }
  .die-row span { color: var(--muted); }
  .die-row .shell-field { inline-size: min(100%, 8rem); }
  .actions { display: flex; gap: var(--space-2); flex-wrap: wrap; }
  p { color: var(--error); margin: 0; }
</style>
