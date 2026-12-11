<script lang="ts">
  import CompanionDialog from '../game/runtime/CompanionDialog.svelte';
  import CombatCommandStatus from './CombatCommandStatus.svelte';
  import type { CombatParticipant } from './model';
  import type { CombatSession } from './session.svelte';

  let { participant, participants, session }: {
    participant: CombatParticipant; participants: CombatParticipant[]; session: CombatSession;
  } = $props();
  const cone = $derived(participant.antimagicCone);
  const busy = $derived(session.busy || session.uncertain);
  const targets = $derived(participants.filter(row => row.id !== participant.id && !row.dead && !row.magicSuppressedSummon?.length));
  let operation = $state<'orient' | 'attestRays'>();
  let direction = $state('');
  let eyeOpen = $state(true);
  let selected = $state<string[]>([]);
  let revision = $state<number>();
  let visit = $state<number>();

  function open(kind: 'orient' | 'attestRays') {
    operation = kind;
    direction = '';
    eyeOpen = true;
    selected = [''];
    revision = session.view?.active?.revision;
    visit = cone?.visit;
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!cone || !operation || busy) return;
    const detail = operation === 'orient'
      ? { direction, eyeOpen: cone.sighted ? eyeOpen : undefined }
      : { targets: selected };
    if (await session.command('creatureAntimagic', { participantId: participant.id, kind: operation, visit, ...detail }, revision)) {
      operation = undefined;
    }
  }
</script>

{#if cone}
  <section class="cb-stat-section" aria-label={cone.name}>
    <h4>{cone.name} · {cone.distanceFeet} ft</h4>
    {#if cone.current}
      <p class="shell-hint">{cone.current.direction}{cone.current.blinded ? ' · Accecato' : ''}{!cone.current.eyeOpen ? ' · Occhio chiuso' : ''}</p>
      {#if cone.sighted}
        <button type="button" class="shell-button" disabled={busy}
          onclick={() => { if (cone?.current) void session.command('creatureAntimagic', {
            participantId: participant.id, kind: 'setEye', zoneId: cone.current.id, eyeOpen: !cone.current.eyeOpen,
          }); }}>
          {cone.current.eyeOpen ? 'Attesta occhio chiuso' : 'Attesta occhio aperto'}
        </button>
      {/if}
    {/if}
    {#if cone.canOrient}<button type="button" class="shell-button" disabled={busy} onclick={() => open('orient')}>Attesta direzione</button>{/if}
    {#if cone.rays && participant.turnActive && targets.length}
      <button type="button" class="shell-button" disabled={busy} onclick={() => open('attestRays')}>Registra mira dei raggi</button>
    {/if}
  </section>
  {#if operation}
    <CompanionDialog title={operation === 'orient' ? 'Attesta direzione del cono' : 'Registra mira dei raggi'} onclose={() => operation = undefined}>
      <form class="cb-form" onsubmit={submit}>
        {#if operation === 'orient'}
          <label class="shell-field">Direzione attestata<input bind:value={direction} maxlength="160" required /></label>
          {#if cone.sighted}<label><input type="checkbox" bind:checked={eyeOpen} /> Occhio aperto</label>{/if}
        {:else}
          {#each selected as _, index (index)}
            <label class="shell-field">Bersaglio del raggio {index + 1}<select bind:value={selected[index]} required>
              <option value="">Seleziona un bersaglio</option>
              {#each targets as target (target.id)}<option value={target.id}>{target.name}</option>{/each}
            </select></label>
          {/each}
          {#if cone.rays && selected.length < cone.rays}
            <button type="button" class="shell-button shell-plain" disabled={busy} onclick={() => selected = [...selected, '']}>Aggiungi un raggio</button>
          {/if}
          {#if selected.length > 1}
            <button type="button" class="shell-button shell-plain" disabled={busy} onclick={() => selected = selected.slice(0, -1)}>Rimuovi l’ultimo raggio</button>
          {/if}
        {/if}
        <button type="submit" class="shell-button shell-primary" disabled={busy}>Conferma</button>
        <CombatCommandStatus {session} onresolved={() => operation = undefined} />
      </form>
    </CompanionDialog>
  {/if}
{/if}
