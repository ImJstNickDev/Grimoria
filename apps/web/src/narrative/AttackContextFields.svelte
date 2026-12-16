<script lang="ts">
  import { readCombat } from '../combat/api';
  import type { Encounter } from '../combat/model';
  import { readInventory, type Item } from '../game/inventory/api';
  import { attackSources } from '../game/hp-model';
  import { campaignPath } from '../campaigns/api';
  import { api } from '../ui/api';
  import AttackRedirectFields from './AttackRedirectFields.svelte';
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
  const weaponId = helpId + '-weapon';
  const handsId = helpId + '-hands';
  const mountedId = helpId + '-mounted';
  const otherHandsId = helpId + '-other-hands';
  let encounter = $state<Encounter | null>(null);
  let weapons = $state<Item[]>([]);
  type AttractionBearer = {characterId: string; name: string; effectId: string};
  let curseBearers = $state<AttractionBearer[]>([]);
  const curseCandidates = $derived(curseBearers.filter(person => person.characterId !== attackerId));
  let loadError = $state(false);
  let attempt = $state(0);
  const characters = $derived(people.filter(person => person.characterId && person.characterId !== attackerId));
  const creatures = $derived(encounter?.participants.filter(participant => participant.kind !== 'character') ?? []);
  const selectedWeapon = $derived(circumstances.weaponUse ?? circumstances.weaponGrip);
  const attackWeapon = $derived(weapons.find(item => item.id === selectedWeapon?.itemId));
  const weaponAllocation = $derived(attackWeapon?.gear?.weapon?.allocation);
  const grip = $derived(selectedWeapon?.grip);
  const attackTurn = $derived(encounter?.phase === 'running'
    && encounter.participants.some(person => person.characterId === attackerId && person.turnActive));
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
    api<{candidates: AttractionBearer[]}>(`${campaignPath(campaignId)}/narrative/rolls/missile-attraction`,
      {signal: controller.signal}).then(result => {
      if (!controller.signal.aborted) curseBearers = result.candidates;
    }).catch(() => {
      if (!controller.signal.aborted) curseBearers = [];
    });
    return () => controller.abort();
  });
  $effect(() => {
    void attempt;
    const controller = new AbortController();
    weapons = [];
    if (!attackerId) return;
    readInventory(campaignId, attackerId, controller.signal).then(result => {
      if (controller.signal.aborted) return;
      weapons = result.items.filter(item => item.gear?.equipped
        && (item.gear.weapon?.gripRequirement || (item.gear.weapon?.allocation && item.gear.attuned)));
      const choice = circumstances.weaponUse ?? circumstances.weaponGrip;
      if (choice && !weapons.some(item => item.id === choice.itemId && item.revision === choice.itemRevision)) {
        circumstances.weaponUse = undefined;
        circumstances.weaponGrip = undefined;
      }
    }).catch(() => {
      if (!controller.signal.aborted) {
        circumstances.weaponUse = undefined;
        circumstances.weaponGrip = undefined;
      }
    });
    return () => controller.abort();
  });
  function chooseWeapon(id: string) {
    const item = weapons.find(candidate => candidate.id === id);
    const weapon = item?.gear?.weapon;
    circumstances.weaponUse = undefined;
    circumstances.weaponGrip = undefined;
    if (!item || !weapon) return;
    const selected = { itemId: item.id, itemRevision: item.revision };
    if (weapon.allocation && item.gear?.attuned) {
      circumstances.weaponUse = { ...selected, held: false, ...(weapon.gripRequirement ? {grip:{}} : {}) };
    } else if (weapon.gripRequirement) {
      circumstances.weaponGrip = { ...selected, grip: {} };
      const mode = weapon.gripAttackMode ?? weapon.options?.find(option => option.attackMode === 'melee' || option.attackMode === 'ranged')?.attackMode;
      if (mode === 'melee' || mode === 'ranged') {
        circumstances.attackMode = mode;
        circumstances.attackSource = mode === 'melee' ? 'meleeWeapon' : 'rangedWeapon';
      }
    }
  }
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
    {#if weapons.length}
      <div class="shell-field">
        <label for={weaponId}>{weapons.some(item => item.gear?.weapon?.gripRequirement) ? 'Arma impugnata' : 'Arma con ripartizione'}</label>
        <select id={weaponId} value={selectedWeapon?.itemId ?? ''} onchange={event => chooseWeapon(event.currentTarget.value)}>
          <option value="">Nessuna arma selezionata</option>
          {#each weapons as item (item.id)}<option value={item.id}>{item.name}</option>{/each}
        </select>
      </div>
      {#if grip}
        <div class="shell-field">
          <label for={handsId}>Mani usate nel tiro</label>
          <select id={handsId} bind:value={grip.hands}>
            <option value={undefined}>Attesta l’impugnatura</option>
            {#if attackWeapon?.gear?.weapon?.gripRequirement?.whileMounted}<option value={1}>Una mano</option>{/if}
            <option value={2}>Due mani</option>
          </select>
        </div>
        {#if attackWeapon?.gear?.weapon?.gripRequirement?.whileMounted}
        <div class="shell-field">
          <label for={mountedId}>Posizione per questo tiro</label>
          <select id={mountedId} bind:value={grip.mountedAtTable}>
            <option value={undefined}>Usa la posizione dell’incontro, se registrata</option>
            <option value={true}>In sella al tavolo</option>
            <option value={false}>Fuori sella al tavolo</option>
          </select>
        </div>
        {/if}
        <div class="shell-field">
          <label for={otherHandsId}>Mani occupate da altri oggetti</label>
          <select id={otherHandsId} bind:value={grip.otherHandsAtTable}
            required={attackWeapon?.gear?.weapon?.otherHandsUnverified ?? false}>
            <option value={undefined}>{attackWeapon?.gear?.weapon?.otherHandsUnverified ? 'Attesta le altre mani occupate' : 'Usa i dati registrati'}</option>
            <option value={0}>Nessuna</option>
            <option value={1}>Una</option>
            <option value={2}>Due</option>
          </select>
        </div>
      {/if}
      {#if circumstances.weaponUse && weaponAllocation}
        <label><input type="checkbox" bind:checked={circumstances.weaponUse.held} />
          L’attaccante impugna e usa quest’arma per il tiro
        </label>
        {#if attackTurn && weaponAllocation.trigger === 'attackAction'}
          <label>
            Azione spesa con quest’arma
            <select value={circumstances.weaponUse.attackAction?.pool ?? ''} onchange={event => {
              const weapon = circumstances.weaponUse;
              if (!weapon) return;
              const pool = event.currentTarget.value;
              weapon.attackAction = pool === 'action' || pool === 'actionSurge' ? {pool} : undefined;
              weapon.armor = undefined;
            }}>
              <option value="">Nessuna nuova azione</option>
              <option value="action">Azione di Attacco</option>
              <option value="actionSurge">Azione di Attacco con Azione Impetuosa</option>
            </select>
          </label>
        {/if}
        {#if attackTurn && ((weaponAllocation.trigger === 'firstAttackOnOwnTurn' && weaponAllocation.armor == null)
          || circumstances.weaponUse.attackAction)}
          <label>
            Bonus trasferito alla CA
            <select bind:value={circumstances.weaponUse.armor}>
              <option value={undefined}>Indica la scelta del giocatore</option>
              {#each Array.from({ length: weaponAllocation.total + 1 }, (_, amount) => amount) as amount}
                <option value={amount}>{amount}</option>
              {/each}
            </select>
          </label>
        {:else if weaponAllocation.armor != null}
          <small>{weaponAllocation.armor} alla CA · {weaponAllocation.total - weaponAllocation.armor} al tiro per colpire
            · {weaponAllocation.trigger === 'attackAction' ? weaponAllocation.total : weaponAllocation.total - weaponAllocation.armor} ai danni</small>
        {/if}
      {/if}
    {/if}
    <label>
      Tipo di attacco
      <select value={circumstances.attackMode ?? ''} onchange={event => {
        const mode = event.currentTarget.value;
        circumstances.attackMode = mode === 'melee' || mode === 'ranged' ? mode : undefined;
        if (!circumstances.attackMode) circumstances.targetShieldHeld = undefined;
        if (mode !== 'ranged') {
          circumstances.redirect = undefined;
          circumstances.missileAttraction = undefined;
          if (circumstances.attackSource === 'rangedWeapon') circumstances.attackSource = undefined;
        }
      }}>
        <option value="">Non verificato al tavolo</option>
        <option value="melee">In mischia</option>
        <option value="ranged">A distanza</option>
      </select>
    </label>
    {#if circumstances.attackMode !== 'melee' && curseCandidates.length}
      <label>Fonte dell’attacco
        <select value={circumstances.attackSource ?? ''} onchange={event => {
          const value = event.currentTarget.value as AttackCircumstances['attackSource'] | '';
          circumstances.attackSource = value || undefined;
          if (value !== 'rangedWeapon') circumstances.missileAttraction = undefined;
        }}>
          <option value="">Non verificata al tavolo</option>
          {#each (['rangedWeapon', 'meleeWeapon', 'spellAttack', 'otherAttack'] as const) as source (source)}
            {#if source !== 'rangedWeapon' || circumstances.attackMode === 'ranged'}<option value={source}>{attackSources[source]}</option>{/if}
          {/each}
        </select>
      </label>
      {#if circumstances.attackSource === 'rangedWeapon'}
        <label>Maledizione entro 10 piedi dal bersaglio
          <select value={circumstances.missileAttraction?.kind === 'nearby'
              ? circumstances.missileAttraction.effectId : circumstances.missileAttraction?.kind ?? ''}
            onchange={event => {
              const value = event.currentTarget.value;
              const bearer = curseCandidates.find(person => person.effectId === value);
              circumstances.missileAttraction = bearer
                ? {kind: 'nearby', characterId: bearer.characterId, effectId: bearer.effectId}
                : value === 'noneInRange' ? {kind: 'noneInRange'} : undefined;
              if (bearer) {
                circumstances.redirect = undefined;
                circumstances.targetShieldHeld = undefined;
              }
            }}>
            <option value="">Verifica al tavolo</option>
            <option value="noneInRange">Nessun portatore entro 10 piedi</option>
            {#each curseCandidates as bearer (bearer.effectId)}<option value={bearer.effectId}>{bearer.name}</option>{/each}
          </select>
        </label>
        {#if circumstances.missileAttraction?.kind === 'nearby'}
          <label>Distanza dal bersaglio originale in piedi
            <input type="number" min="0" max="10" step="1" bind:value={circumstances.missileAttraction.distanceFeet} />
          </label>
        {/if}
      {/if}
    {/if}
    {#if circumstances.attackMode === 'ranged' && encounter?.phase === 'running' && circumstances.missileAttraction?.kind !== 'nearby'}
      <AttackRedirectFields {campaignId} candidates={characters.flatMap(person =>
        person.characterId && !(target?.kind === 'character' && target.characterId === person.characterId)
          ? [{characterId:person.characterId,name:person.name}] : [])} bind:value={circumstances.redirect} />
    {/if}
    {#if (target.kind === 'character' || circumstances.missileAttraction?.kind === 'nearby') && circumstances.attackMode && !circumstances.redirect}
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
    {#if circumstances.redirect || circumstances.missileAttraction?.kind === 'nearby'}
      <small>Le altre circostanze riguardano il bersaglio effettivo.</small>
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
