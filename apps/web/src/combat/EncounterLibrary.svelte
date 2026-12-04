<script lang="ts">
  import { tick } from 'svelte';
  import { type Person } from '../campaigns/api';
  import CompanionDialog from '../game/runtime/CompanionDialog.svelte';
  import Icon from '../ui/Icon.svelte';
  import CombatCommandStatus from './CombatCommandStatus.svelte';
  import CreatureFields from './CreatureFields.svelte';
  import CreaturePicker from './CreaturePicker.svelte';
  import { combatModes, defaultVisibility, type CreatureSeed, type Definition, type DefinitionDraft } from './model';
  import type { CombatSession } from './session.svelte';

  let { campaignId, people, session, compendiumAvailable, onstart }: {
    campaignId: string; people: Person[]; session: CombatSession; compendiumAvailable: boolean; onstart: () => void;
  } = $props();

  let query = $state('');
  let editor = $state<DefinitionDraft>();
  let editorRevision = $state(0);
  let editorTitle = $state<HTMLInputElement>();
  let selected = $state<number>();
  let picker = $state(false);
  let improvised = $state(false);
  let starting = $state<DefinitionDraft>();
  let characters = $state<string[]>([]);
  let pendingAction = $state<'save' | 'start'>();
  const entries = $derived((session.view?.definitions ?? []).filter(entry =>
    [entry.title, ...entry.creatures.map(creature => creature.name)].some(value =>
      value.toLocaleLowerCase('it').includes(query.trim().toLocaleLowerCase('it')),
    ),
  ));
  const candidates = $derived(people.filter(person => person.role === 'player' && person.activeCharacterId));
  const writing = $derived(session.busy || session.uncertain);

  async function edit(definition?: Definition, quick = false) {
    if (editor && !window.confirm('Vuoi scartare le modifiche a questo incontro?')) return;
    editor = definition
      ? structuredClone($state.snapshot(definition))
      : { title: '', notes: '', mode: 'discover', creatures: [] };
    editorRevision = definition?.revision ?? 0;
    improvised = quick;
    selected = undefined;
    picker = false;
    await tick();
    editorTitle?.focus();
  }

  function closeEditor() {
    editor = undefined;
    selected = undefined;
    picker = false;
  }

  function addCreature(seed?: CreatureSeed) {
    if (!editor) return;
    editor.creatures.push(seed ?? {
      name: '', kind: 'enemy', quantity: 1, maxHp: 1, armorClass: 10, speedFeet: 30,
      visibility: { ...defaultVisibility },
    });
    selected = editor.creatures.length - 1;
    picker = false;
  }

  function removeCreature(index: number) {
    editor?.creatures.splice(index, 1);
    selected = undefined;
  }

  function prepareStart(definition: DefinitionDraft) {
    starting = definition;
    characters = candidates.map(person => person.activeCharacterId!);
  }

  function onresolution() {
    if (pendingAction === 'save') closeEditor();
    else if (pendingAction === 'start') {
      starting = undefined;
      closeEditor();
      onstart();
    }
    pendingAction = undefined;
  }

  export function resolvePending() { onresolution(); }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    if (!editor || writing) return;
    if (improvised) {
      prepareStart(editor);
      return;
    }
    const { id, title, notes, creatures, mode } = $state.snapshot(editor);
    pendingAction = 'save';
    if (await session.command('saveDefinition', { id, title, notes, creatures, mode }, editorRevision)) onresolution();
    else if (!session.uncertain) pendingAction = undefined;
  }

  async function start(event: SubmitEvent) {
    event.preventDefault();
    if (!starting || writing) return;
    const { id, title, mode, creatures, notes } = $state.snapshot(starting);
    const revision = 'revision' in starting && typeof starting.revision === 'number' ? starting.revision : 0;
    const payload = id ? { definitionId: id, characters: [...characters] } : { title, mode, creatures, notes, characters: [...characters] };
    pendingAction = 'start';
    if (await session.command('startEncounter', payload, revision)) onresolution();
    else if (!session.uncertain) pendingAction = undefined;
  }
</script>

{#if editor}
  <section class="cb-library-editor" aria-label="Preparazione dell’incontro" data-pwa-update-blocked>
    <div class="cb-section-heading">
      <h3>{editor.id ? 'Modifica incontro' : improvised ? 'Incontro improvvisato' : 'Nuovo incontro'}</h3>
      <button type="button" class="shell-button" disabled={writing} onclick={() => {
        if (window.confirm('Vuoi scartare le modifiche a questo incontro?')) closeEditor();
      }}><Icon name="arrow-left" size={16} /> Libreria</button>
    </div>
    <form class="cb-form" onsubmit={save}>
      <fieldset class="cb-fieldset cb-fields" disabled={writing}>
        <legend class="cb-sr-only">Dati dell’incontro</legend>
        <label class="shell-field">Titolo<input bind:this={editorTitle} required maxlength="160" bind:value={editor.title} /></label>
        <label class="shell-field">Visibilità dell’iniziativa
          <select bind:value={editor.mode}>
            {#each Object.entries(combatModes) as [mode, label]}<option value={mode}>{label}</option>{/each}
          </select>
        </label>
        <label class="shell-field cb-span">Note private<textarea rows="2" maxlength="16000" bind:value={editor.notes}></textarea></label>
      </fieldset>
      <section class="cb-roster" aria-label="Creature previste">
        <div class="cb-section-heading">
          <h4>Creature previste</h4>
          <div class="cb-actions">
            {#if compendiumAvailable}<button type="button" class="shell-button" disabled={writing}
              aria-expanded={picker} onclick={() => {picker = !picker; selected = undefined;}}>Dal Compendium</button>{/if}
            <button type="button" class="shell-button" disabled={writing} onclick={() => addCreature()}><Icon name="plus" size={16} /> Creatura improvvisata</button>
          </div>
        </div>
        {#if picker}<CreaturePicker {campaignId} onPick={addCreature} />{/if}
        {#if !editor.creatures.length && !picker}
          <p class="shell-hint">Aggiungi le creature per preparare l’incontro. Potrai scegliere i personaggi al momento dell’avvio.</p>
        {:else if editor.creatures.length}
          <ol class="cb-list">
            {#each editor.creatures as creature, index}
              <li>
                <div class="cb-seed-row">
                  <button type="button" class="shell-button" aria-expanded={selected === index} disabled={writing}
                    onclick={() => { selected = selected === index ? undefined : index; picker = false; }}>
                    <Icon name="chevron-right" size={16} /> <span>{creature.name || 'Creatura senza nome'}</span><small>×{creature.quantity ?? '—'}</small>
                  </button>
                  <button type="button" class="shell-button" aria-label={'Rimuovi ' + (creature.name || 'creatura senza nome')}
                    disabled={writing} onclick={() => removeCreature(index)}><Icon name="x" size={16} /></button>
                </div>
                {#if selected === index}
                  <div class="cb-seed-fields"><CreatureFields bind:seed={editor.creatures[index]} {people} disabled={writing} /></div>
                {/if}
              </li>
            {/each}
          </ol>
        {/if}
      </section>
      <div class="cb-actions">
        <button type="submit" class="shell-button shell-primary" disabled={writing || !editor.title.trim()
          || editor.creatures.some(creature => !creature.name.trim() || !creature.quantity || !creature.maxHp)}>
          {improvised ? 'Scegli i partecipanti' : 'Salva incontro'}
        </button>
      </div>
    </form>
  </section>
{:else}
  <section aria-label="Libreria incontri">
    <div class="cb-section-heading cb-library-bar">
      <label class="shell-field cb-search">Cerca incontro <input type="search" placeholder="Titolo o creatura" bind:value={query} /></label>
      <div class="cb-actions">
        <button type="button" class="shell-button" disabled={!session.view?.sessionId || !!session.view.active || writing}
          onclick={() => edit(undefined, true)}>Improvvisa incontro</button>
        <button type="button" class="shell-button shell-primary" disabled={!session.view || writing}
          onclick={() => edit()}><Icon name="plus" size={16} /> Nuovo incontro</button>
      </div>
    </div>
    {#if !session.view?.sessionId}<p class="shell-hint">Apri una sessione per avviare un incontro.</p>{/if}
    {#if entries.length}
      <ul class="cb-list cb-library-list">
        {#each entries as entry (entry.id)}
          <li>
            <div class="cb-library-entry">
              <div>
                <button class="shell-button cb-entry-name" type="button" disabled={writing} onclick={() => edit(entry)}>{entry.title}</button>
                <p class="shell-hint">{entry.creatures.length
                  ? entry.creatures.map(creature => creature.name + ' ×' + creature.quantity).join(' · ')
                  : 'Nessuna creatura prevista'}</p>
              </div>
              <div class="cb-actions">
                <button class="shell-button" type="button" disabled={writing} aria-label={'Duplica ' + entry.title}
                  onclick={() => session.command('duplicateDefinition', {id: entry.id}, entry.revision)}>Duplica</button>
                <button class="shell-button shell-plain" type="button"
                  disabled={writing || !session.view?.sessionId || !!session.view.active}
                  aria-label={'Avvia ' + entry.title} onclick={() => prepareStart(entry)}>Avvia</button>
              </div>
            </div>
          </li>
        {/each}
      </ul>
    {:else}
      <p class="cb-empty">{query ? 'Nessun incontro corrisponde alla ricerca.' : session.view ? 'La libreria degli incontri è vuota.' : 'Caricamento della libreria…'}</p>
    {/if}
  </section>
{/if}

{#if starting}
  <CompanionDialog title="Partecipanti all’incontro" busy={session.busy} onclose={() => starting = undefined}>
    <CombatCommandStatus {session} onresolved={onresolution} />
    <form class="cb-form" onsubmit={start}>
      <p class="cb-dialog-context">{starting.title}</p>
      {#if candidates.length}
        <fieldset class="cb-fieldset cb-check-list" disabled={writing}>
          <legend>Personaggi da includere</legend>
          {#each candidates as person (person.accountId)}
            <label class="cb-check"><input type="checkbox" value={person.activeCharacterId} bind:group={characters} /> {person.characterName ?? person.displayName}</label>
          {/each}
        </fieldset>
      {:else}
        <p class="shell-hint">Nessun personaggio attivo tra i giocatori.</p>
      {/if}
      <button class="shell-button shell-primary" disabled={writing || !session.view?.sessionId || !!session.view.active
        || (!characters.length && !starting.creatures.length)}>Avvia incontro</button>
    </form>
  </CompanionDialog>
{/if}
