<script lang="ts">
  import { searchCatalog, type CatalogItem } from '../catalog/api';
  import CompanionDialog from '../game/runtime/CompanionDialog.svelte';
  import CombatCommandStatus from './CombatCommandStatus.svelte';
  import { combatError } from './api';
  import type { CombatParticipant } from './model';
  import type { CombatSession } from './session.svelte';

  const expert = 'class.tasha.expert-sidekick';
  let { campaignId, participant, session }: {
    campaignId: string; participant: CombatParticipant; session: CombatSession;
  } = $props();
  let opened = $state<{ encounterId: string; revision: number; level?: 1 | 2 }>();
  let classes = $state.raw<CatalogItem[]>([]);
  let classRelease = $state('');
  let language = $state('');
  let friendship = $state(false);
  let speech = $state(false);
  let groupConfirmed = $state(false);
  let face = $state<number>();
  let error = $state('');
  let loading = $state(false);

  const advancement = $derived(participant.sidekick);
  const active = $derived(session.view?.active);
  const busy = $derived(session.busy || session.uncertain);
  const available = $derived(active?.phase === 'preparation' && !session.view?.mechanicsSuspended
    && !participant.summonId && !participant.transformedObject && !participant.dead);
  const stale = $derived(!!opened && (!available || active?.id !== opened.encounterId
    || active?.revision !== opened.revision || advancement?.level !== opened.level));
  const languages = $derived.by(() => {
    const listed = participant.statBlock?.languages;
    if (!Array.isArray(listed)) return [];
    return listed.flatMap((item: unknown) => {
      if (typeof item !== 'object' || item === null || !('target' in item) || typeof item.target !== 'string') return [];
      return [item.target];
    });
  });
  const canAdopt = $derived.by(() => {
    const challenge = participant.statBlock?.challenge;
    return !!participant.reference && !participant.creatureProgression && ['ally', 'neutral', 'enemy'].includes(participant.kind) && languages.length > 0
      && typeof challenge === 'number' && challenge >= 0 && challenge <= .5;
  });
  const chosen = $derived(classes.find(item => item.releaseId === classRelease));
  const validRoll = $derived(face !== undefined && Number.isSafeInteger(face) && face >= 1
    && advancement !== undefined && face <= advancement.hitDice.sides);
  const ready = $derived(groupConfirmed && (opened?.level === 1 ? validRoll : !!chosen && !!language && friendship && speech));

  $effect(() => {
    if (!opened || opened.level) return;
    const controller = new AbortController();
    loading = true;
    void searchCatalog(campaignId, { q:'Expert Sidekick', kind:'class', source:'', offset:0 }, 'en', controller.signal)
      .then(result => {
        if (controller.signal.aborted) return;
        classes = result.items.filter(item => item.id === expert && item.packId === 'official.tasha');
        if (classes.length === 1) classRelease = classes[0].releaseId;
      })
      .catch(reason => {
        if (!controller.signal.aborted) error = combatError(reason, 'Impossibile leggere la classe Expert dal Compendium.');
      })
      .finally(() => { if (!controller.signal.aborted) loading = false; });
    return () => controller.abort();
  });

  function open() {
    if (!available || !active || active.revision === undefined || busy) return;
    classes = [];
    classRelease = '';
    language = languages[0] ?? '';
    friendship = false;
    speech = false;
    groupConfirmed = false;
    face = undefined;
    error = '';
    loading = false;
    opened = { encounterId: active.id, revision: active.revision, level: advancement?.level };
  }

  function languageLabel(target: string) {
    const name = target.split('.').at(-1)?.replace(/^language-/, '') ?? target;
    return name === 'common' ? 'Comune' : name.replaceAll('-', ' ');
  }

  function close() { opened = undefined; }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!opened || !ready || stale || busy) return;
    const { encounterId, revision, level } = opened;
    const participantId = participant.id;
    if (level === 1) {
      if (await session.command('advanceSidekick', { participantId, expectedLevel:level,
        groupLevel:2, hitDieRoll:face }, revision, encounterId)) close();
    } else if (chosen) {
      if (await session.command('adoptSidekick', { participantId,
        classSource:{ releaseId:chosen.releaseId, entryId:chosen.id, revision:chosen.revision },
        spokenLanguage:language, groupLevel:1, confirmFriendship:friendship, confirmSpeech:speech }, revision, encounterId)) close();
    }
  }
</script>

{#if advancement || available && canAdopt}
  <section class="cb-stat-section" aria-label="Compagno Expert">
    <h4>Compagno Expert</h4>
    {#if advancement}
      <p class="shell-hint">Livello {advancement.level} · Dadi Vita {advancement.hitDice.count}d{advancement.hitDice.sides}</p>
      <p class="shell-hint">Combat registra livello, Dadi Vita e PF massimi. Lo Scatto di Azione Scaltra è disponibile se il privilegio acquisito lo dichiara. Le altre opzioni di classe si risolvono al tavolo.</p>
    {/if}
    {#if available && (!advancement || advancement.level === 1)}
      <button class="shell-button" type="button" disabled={busy} onclick={open}>
        {advancement ? 'Registra il livello 2' : 'Adotta come Expert'}
      </button>
    {/if}
  </section>
{/if}

{#if opened}
  <CompanionDialog title={opened.level ? 'Avanza il compagno Expert' : 'Adotta un compagno Expert'} busy={session.busy} onclose={close}>
    <CombatCommandStatus {session} onresolved={close} />
    {#if stale && !busy}
      <p class="shell-hint" role="status">L’incontro è cambiato. Riapri il comando per verificare il compagno.</p>
    {/if}
    <form class="cb-form" onsubmit={submit}>
      <p>{participant.name}</p>
      {#if opened.level === 1 && advancement}
        <p>Il tiro aumenta i PF massimi del compagno. I PF correnti conservano il valore registrato.</p>
        <label class="shell-field">Risultato del d{advancement.hitDice.sides} fisico
          <input type="number" min="1" max={advancement.hitDice.sides} step="1" bind:value={face} required disabled={busy || stale} />
        </label>
        <label class="cb-check"><input type="checkbox" bind:checked={groupConfirmed} disabled={busy || stale} /> Il livello medio del gruppo è salito da 1 a 2</label>
      {:else}
        {#if loading}<p role="status">Lettura della classe nel Compendium…</p>{/if}
        {#if error}<p class="shell-alert" role="alert">{error}</p>{/if}
        {#if !loading && !error && !classes.length}<p class="shell-hint">La classe Expert di Tasha deve essere disponibile nel Compendium della campagna.</p>{/if}
        {#if classes.length}
          <label class="shell-field">Classe nel Compendium
            <select bind:value={classRelease} required disabled={busy || stale}>
              {#each classes as entry (entry.releaseId)}<option value={entry.releaseId}>{entry.sourceName} · revisione {entry.revision}</option>{/each}
            </select>
          </label>
        {/if}
        <label class="shell-field">Lingua che la creatura sa parlare
          <select bind:value={language} required disabled={busy || stale}>
            {#each languages as target (target)}<option value={target}>{languageLabel(target)}</option>{/each}
          </select>
        </label>
        <label class="cb-check"><input type="checkbox" bind:checked={speech} disabled={busy || stale} /> Il profilo conferma che la creatura parla questa lingua</label>
        <label class="cb-check"><input type="checkbox" bind:checked={friendship} disabled={busy || stale} /> La creatura ha un rapporto di fiducia con il gruppo</label>
        <label class="cb-check"><input type="checkbox" bind:checked={groupConfirmed} disabled={busy || stale} /> Il livello medio del gruppo è 1</label>
      {/if}
      <button class="shell-button shell-primary" type="submit" disabled={!ready || stale || busy}>
        {opened.level ? 'Registra avanzamento' : 'Registra adozione'}
      </button>
    </form>
  </CompanionDialog>
{/if}
