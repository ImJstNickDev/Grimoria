<script lang="ts">
  import { damageTypes, hpInteger, maxHitPoints } from '../game/hp-model';
  import CompanionDialog from '../game/runtime/CompanionDialog.svelte';
  import NumberKeypad from '../game/runtime/NumberKeypad.svelte';
  import CombatCommandStatus from './CombatCommandStatus.svelte';
  import type { CombatParticipant, CreatureDamageType, CreatureWeb } from './model';
  import type { CombatSession } from './session.svelte';

  let { participant, session, isDm }: {participant: CombatParticipant; session: CombatSession; isDm: boolean} = $props();
  let dialog = $state<{ kind: 'escape' | 'damage'; web: CreatureWeb }>();
  let revision = $state<number>();
  let natural = $state<number>();
  let total = $state<number>();
  let count = 0;
  let parts = $state<{id: number; type: CreatureDamageType; amount?: number}[]>([]);
  const writing = $derived(session.busy || session.uncertain);
  const currentRevision = $derived(isDm ? session.view?.active?.revision : participant.economy?.revision);
  const hit = $derived(dialog?.kind === 'damage' && (natural === 20 || (natural !== 1 && total !== undefined && total >= (dialog.web.armorClass ?? 0))));
  const canEscape = $derived(!!participant.turnActive && (participant.economy?.pools?.some(pool => pool.id === 'action' && pool.available) ?? true));
  const types = Object.entries(damageTypes).filter(([type]) => type !== 'generic') as [CreatureDamageType, string][];

  function open(kind: 'escape' | 'damage', web: CreatureWeb) {
    dialog = {kind, web};
    revision = currentRevision;
    natural = undefined;
    total = undefined;
    parts = [{id: ++count, type: 'slashing'}];
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!dialog || total === undefined || !Number.isInteger(total) || revision !== currentRevision) return;
    const common = { participantId: participant.id, webId: dialog.web.id, total };
    const accepted = dialog.kind === 'escape' ? await session.command('escapeCreatureWeb', common, revision)
      : await session.command('damageCreatureWeb', {...common, natural, parts: hit ? parts.map(({type, amount}) => ({type, amount})) : []}, revision);
    if (accepted) dialog = undefined;
  }
</script>

{#if participant.webs?.length}
  <section class="cb-stat-section" aria-label="Ragnatele">
    <h4>Ragnatele</h4>
    <ul class="cb-list">
      {#each participant.webs as web (web.id)}
        <li>
          <p>Forza CD {web.escapeDc}{#if isDm} · CA {web.armorClass} · {web.hitPoints}/{web.maximum} PF{/if}</p>
          {#if isDm && (web.immunities?.length || web.vulnerabilities?.length)}
            <p class="shell-hint">
              {#if web.immunities?.length}Immunità a {web.immunities.map(type => damageTypes[type].toLowerCase()).join(', ')}{/if}
              {#if web.vulnerabilities?.length}{web.immunities?.length ? ' · ' : ''}Vulnerabilità a {web.vulnerabilities.map(type => damageTypes[type].toLowerCase()).join(', ')}{/if}
            </p>
          {/if}
          <div class="cb-actions">
            <button type="button" class="shell-button" disabled={writing || !canEscape} onclick={() => open('escape',web)}>Tenta di liberarti · Azione</button>
            {#if isDm}
              <button type="button" class="shell-button" disabled={writing} onclick={() => open('damage',web)}>Registra attacco alla ragnatela</button>
            {/if}
          </div>
        </li>
      {/each}
    </ul>
  </section>
{/if}

{#if dialog}
  <CompanionDialog title={dialog.kind === 'escape' ? 'Liberarsi dalla ragnatela' : 'Attacco alla ragnatela'} busy={writing} onclose={() => dialog = undefined}>
    <CombatCommandStatus {session} onresolved={() => dialog = undefined} />
    {#if revision !== currentRevision && !writing}<p class="shell-hint">Lo stato è cambiato. Riapri la ragnatela per usare la revisione aggiornata.</p>{/if}
    <form class="cb-form" onsubmit={submit}>
      {#if dialog.kind === 'escape'}
        <label class="shell-field">Totale fisico della prova di Forza · CD {dialog.web.escapeDc}<input type="number" step="1" bind:value={total} required /></label>
      {:else}
        <NumberKeypad label="Faccia del d20 fisico usata" min={1} max={20} value={natural} onchange={value => natural = value} />
        <label class="shell-field">Totale per colpire · CA {dialog.web.armorClass}<input type="number" step="1" bind:value={total} required /></label>
        {#if hit}
          {#each parts as part, index (part.id)}
            <label class="shell-field">Tipo di danno<select bind:value={part.type}>
              {#each types as [type, name] (type)}<option value={type}>{name}</option>{/each}
            </select></label>
            <NumberKeypad label="Totale fisico di danno" min={0} max={maxHitPoints} value={part.amount} onchange={value => part.amount = value} />
            {#if parts.length > 1}<button type="button" class="shell-button shell-plain" onclick={() => parts = parts.filter((_, position) => position !== index)}>Rimuovi parte</button>{/if}
          {/each}
          <button type="button" class="shell-button" disabled={parts.length >= 32}
            onclick={() => parts = [...parts, {id: ++count, type: 'slashing'}]}>Aggiungi parte di danno</button>
        {/if}
      {/if}
      <button class="shell-button shell-primary" disabled={writing || revision !== currentRevision || !Number.isInteger(total)
        || (dialog.kind === 'damage' && (natural === undefined || (hit && parts.some(part => !hpInteger(part.amount)))))}>Conferma</button>
    </form>
  </CompanionDialog>
{/if}
