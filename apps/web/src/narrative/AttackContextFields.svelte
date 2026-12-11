<script lang="ts">
  import { readCombat } from '../combat/api';
  import type { Encounter } from '../combat/model';
  import type { Person } from './model';
  import type { AttackCircumstances, AttackTarget } from './rolls';

  let { campaignId, people, attackerId, target = $bindable(), circumstances = $bindable() }: {
    campaignId: string;
    people: Person[];
    attackerId?: string | null;
    target?: AttackTarget;
    circumstances: AttackCircumstances;
  } = $props();
  const helpId = $props.id();
  let encounter = $state<Encounter | null>(null);
  let loadError = $state(false);
  let attempt = $state(0);
  const characters = $derived(people.filter(person => person.characterId && person.characterId !== attackerId));
  const creatures = $derived(encounter?.participants.filter(participant => participant.kind !== 'character') ?? []);
  const fields: { key: 'withinFiveFeet' | 'attackerSeesTarget' | 'targetSeesAttacker'; title: string }[] = [
    { key: 'withinFiveFeet', title: 'Il bersaglio è entro 5 piedi' },
    { key: 'attackerSeesTarget', title: 'L’attaccante vede il bersaglio' },
    { key: 'targetSeesAttacker', title: 'Il bersaglio vede l’attaccante' },
  ];
  const selected = $derived(target?.kind === 'character' ? 'character:' + target.characterId
    : target?.kind === 'creature' ? 'creature:' + target.participantId : '');
  const selectedReserved = $derived.by(() => {
    const current = target;
    return current?.kind === 'creature' && creatures.some(creature => creature.id === current.participantId && creature.visibility?.identity === false);
  });
  $effect(() => {
    void attempt;
    const controller = new AbortController();
    loadError = false;
    readCombat(campaignId, controller.signal, true).then(view => {
      if (controller.signal.aborted) return;
      encounter = view.active;
      const current = target;
      if (current?.kind === 'creature' && (current.encounterId !== encounter?.id
        || !encounter.participants.some(participant => participant.id === current.participantId))) {
        target = undefined;
        circumstances = {};
      }
    }).catch(() => {
      if (!controller.signal.aborted) loadError = true;
    });
    return () => controller.abort();
  });
  function select(key: string) {
    const [kind, id] = key.split(':');
    if (kind === 'character' && characters.some(person => person.characterId === id)) {
      target = { kind, characterId: id };
    } else if (kind === 'creature' && encounter && creatures.some(creature => creature.id === id)) {
      target = { kind, encounterId: encounter.id, participantId: id };
    } else {
      target = undefined;
    }
    circumstances = {};
  }
  $effect(() => {
    if (attackerId && target?.kind === 'character' && target.characterId === attackerId) {
      target = undefined;
      circumstances = {};
    }
  });
</script>

<label>
  Bersaglio del tiro
  <select value={selected} aria-describedby={helpId} required onchange={event => select(event.currentTarget.value)}>
    <option value="">Seleziona un bersaglio</option>
    {#if characters.length}<optgroup label="Personaggi">
      {#each characters as person (person.characterId)}
        <option value={'character:' + person.characterId}>{person.name}</option>
      {/each}
    </optgroup>{/if}
    {#if creatures.length}<optgroup label="Creature dell’incontro">
      {#each creatures as creature (creature.id)}
        <option value={'creature:' + creature.id}>{creature.name}</option>
      {/each}
    </optgroup>{/if}
  </select>
</label>
<small id={helpId}>{selectedReserved
  ? 'Identità riservata. Il giocatore riceve solo le indicazioni per il tiro.'
  : 'Il bersaglio è visibile soltanto al Dungeon Master.'}</small>
{#if loadError}<div class="n-actions">
  <small role="status">Elenco delle creature non disponibile.</small>
  <button type="button" onclick={() => attempt++}>Ricarica incontro</button>
</div>{/if}
{#if target}<details>
  <summary>Circostanze del tiro <small>(facoltative)</small></summary>
  <div class="n-stack attack-facts">
    <label>
      Tipo di attacco
      <select value={circumstances.attackMode ?? ''} onchange={event => {
        const mode = event.currentTarget.value;
        circumstances.attackMode = mode === 'melee' || mode === 'ranged' ? mode : undefined;
        if (!circumstances.attackMode) circumstances.targetShieldHeld = undefined;
      }}>
        <option value="">Non verificato al tavolo</option>
        <option value="melee">In mischia</option>
        <option value="ranged">A distanza</option>
      </select>
    </label>
    {#if target.kind === 'character' && circumstances.attackMode}
      <label>
        Il bersaglio impugna lo scudo equipaggiato
        <select value={circumstances.targetShieldHeld === undefined ? '' : String(circumstances.targetShieldHeld)}
          onchange={event => {
            const value = event.currentTarget.value;
            circumstances.targetShieldHeld = value ? value === 'true' : undefined;
          }}>
          <option value="">Non verificato al tavolo</option>
          <option value="true">Sì</option>
          <option value="false">No</option>
        </select>
      </label>
    {/if}
    {#each fields as field (field.key)}
      <label>
        {field.title}
        <select value={circumstances[field.key] === undefined ? '' : String(circumstances[field.key])}
          onchange={event => {
            const value = event.currentTarget.value;
            circumstances[field.key] = value ? value === 'true' : undefined;
          }}>
          <option value="">Non verificato al tavolo</option>
          <option value="true">Sì</option>
          <option value="false">No</option>
        </select>
      </label>
    {/each}
    <label>
      Se l’attaccante è afferrato
      <select bind:value={circumstances.grappleSource}>
        <option value={undefined}>Non verificato o non pertinente</option>
        <option value="targetOnly">È afferrato soltanto dal bersaglio</option>
        <option value="another">È afferrato da almeno un’altra creatura</option>
      </select>
    </label>
  </div>
</details>{/if}

<style>
  small { color: var(--muted); }
  summary { cursor: pointer; }
  .attack-facts { margin-block-start: 0.65rem; }
</style>
