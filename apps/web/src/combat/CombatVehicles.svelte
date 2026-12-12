<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { damageTypeKeys, damageTypes, type DamageType } from '../game/hp-model';
  import CompanionDialog from '../game/runtime/CompanionDialog.svelte';
  import { campaignOverlays } from '../ui/overlay-session';
  import CombatCommandStatus from './CombatCommandStatus.svelte';
  import type { Encounter, EncounterVehicle, SiegeWeapon, VehicleComponent, VehicleTarget } from './model';
  import type { CombatSession } from './session.svelte';

  let { encounter, session }: { encounter: Encounter; session: CombatSession } = $props();
  type Action = { kind: 'damage'; component: VehicleComponent }
    | { kind: 'load' | 'aim' | 'fire'; weaponId: string };
  type DamagePart = { id: number; type: DamageType; amount?: number };

  const sideLabels = { enemy: 'Nemico', ally: 'Alleato', neutral: 'Neutrale' } as const;
  const stageLabels = { empty: 'Scarica', loaded: 'Carica', aimed: 'In mira' } as const;
  const actionLabels = { damage: 'Registra danno', load: 'Carica', aim: 'Mira', fire: 'Fai fuoco' } as const;
  const fieldPrefix = $props.id();
  const targetId = fieldPrefix + '-target';
  let selected = $state<string>();
  let action = $state.raw<Action>();
  let expectedRevision = $state<number>();
  let availableCrew = $state<number>();
  let actionAttested = $state(false);
  let targetKey = $state('');
  let distance = $state<number>();
  let firstDie = $state<number>();
  let secondDie = $state<number>();
  let damageTotal = $state<number>();
  let otherAdvantage = $state(false);
  let otherDisadvantage = $state(false);
  let nextPart = 0;
  let damageParts = $state<DamagePart[]>([]);
  let formTitle = $state<HTMLElement>();
  let detailHeading = $state<HTMLElement>();
  let saved = $state('');

  const vehicles = $derived(encounter.vehicles ?? []);
  const vehicle = $derived(vehicles.find(row => row.id === selected));
  const weapon = $derived(vehicle && action && action.kind !== 'damage' ? vehicle.profile.siegeWeapons[action.weaponId] : undefined);
  const preparation = $derived(vehicle && action && action.kind !== 'damage' ? vehicle.weapons[action.weaponId].preparation : undefined);
  const aimed = $derived(preparation?.stage === 'aimed' ? componentOf(preparation.target) : undefined);
  const busy = $derived(session.busy || session.uncertain);
  const stale = $derived(expectedRevision === undefined || encounter.revision !== expectedRevision);
  const targets = $derived(vehicles.flatMap(row => [
    ...(row.hullHp > 0 ? [{ key: row.id, target: { vehicleId: row.id, component: { kind: 'hull' } } as VehicleTarget,
      label: `${row.name} · Scafo` }] : []),
    ...Object.keys(row.weapons).filter(id => row.weapons[id].hp > 0).map(id => ({
      key: `${row.id}/${id}`, target: { vehicleId: row.id, component: { kind: 'siegeWeapon', weaponId: id } } as VehicleTarget,
      label: `${row.name} · ${weaponName(id)}`,
    })),
  ]));
  const aimTarget = $derived(targets.find(row => row.key === targetKey)?.target);
  const disadvantage = $derived(otherDisadvantage || Boolean(weapon && distance !== undefined && distance > weapon.attack.normalRangeFeet));
  const extraDie = $derived(otherAdvantage !== disadvantage);
  const diceReady = $derived(integer(firstDie, 1, 20) && (!extraDie || integer(secondDie, 1, 20)));
  const natural = $derived(diceReady ? (extraDie ? (otherAdvantage ? Math.max(firstDie!, secondDie!) : Math.min(firstDie!, secondDie!)) : firstDie) : undefined);
  const hit = $derived(aimed && weapon && natural !== undefined
    ? (natural === 20 || (natural !== 1 && natural + weapon.attack.modifier >= aimed.armorClass)) : undefined);
  const duplicatedParts = $derived(new Set(damageParts.map(part => part.type)).size !== damageParts.length);
  const ready = $derived.by(() => {
    if (!vehicle || !action || stale || busy || encounter.phase === 'concluded') return false;
    if (action.kind === 'damage') return !duplicatedParts && damageParts.every(part => integer(part.amount, 0, 4294967295));
    if (!weapon || !actionAttested || !integer(availableCrew, weapon.crew, 65535)) return false;
    if (action.kind === 'aim') return Boolean(aimTarget);
    if (action.kind === 'fire') return Boolean(aimed?.hp && integer(distance, 1, weapon.attack.longRangeFeet)
      && diceReady && (!hit || integer(damageTotal, 0, 4294967295)));
    return true;
  });

  onMount(() => campaignOverlays.register(close));

  function integer(value: number | undefined, min: number, max: number) {
    return value !== undefined && Number.isInteger(value) && value >= min && value <= max;
  }
  function weaponName(id: string) { return id.charAt(0).toUpperCase() + id.slice(1).replaceAll('-', ' '); }
  function componentOf(target: VehicleTarget) {
    const row = vehicles.find(vehicle => vehicle.id === target.vehicleId);
    if (!row) return;
    if (target.component.kind === 'hull') return {
      name: `${row.name} · Scafo`, armorClass: row.profile.hull.armorClass, hp: row.hullHp,
    };
    const id = target.component.weaponId;
    const spec = row.profile.siegeWeapons[id];
    if (spec && row.weapons[id]) return { name: `${row.name} · ${weaponName(id)}`, armorClass: spec.armorClass, hp: row.weapons[id].hp };
  }
  function signed(value: number) { return value < 0 ? `−${Math.abs(value)}` : `+${value}`; }
  function damageLabel(attack: SiegeWeapon['attack']) {
    return attack.damage.map(({type, dice}) => {
      const slug = type.target.split('.').at(-1)?.replace(/^damagetype-/, '') as DamageType;
      return `${dice.count}d${dice.sides}${dice.bonus ? signed(dice.bonus) : ''} ${damageTypes[slug] ?? slug}`;
    }).join(' + ');
  }
  function close() { selected = undefined; action = undefined; saved = ''; }
  function open(row: EncounterVehicle) { selected = row.id; saved = ''; action = undefined; }
  function addDamage() { damageParts.push({ id: nextPart++, type: damageTypeKeys.find(key => !damageParts.some(part => part.type === key)) ?? 'generic' }); }
  async function begin(next: Action) {
    if (busy) return;
    expectedRevision = encounter.revision;
    action = next;
    availableCrew = distance = firstDie = secondDie = damageTotal = undefined;
    actionAttested = otherAdvantage = otherDisadvantage = false;
    targetKey = '';
    saved = '';
    damageParts = [];
    addDamage();
    await tick();
    formTitle?.focus();
  }
  async function backToVehicle() {
    action = undefined;
    await tick();
    detailHeading?.focus();
  }
  async function completed() {
    saved = 'Operazione registrata.';
    await backToVehicle();
  }
  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!ready || !vehicle || !action) return;
    if (action.kind === 'damage') {
      const target = { vehicleId: vehicle.id, component: action.component };
      const parts = damageParts.map(({type, amount}) => ({type, amount}));
      if (await session.command('applyVehicleDamage', {target, parts}, expectedRevision, encounter.id)) await completed();
      return;
    }
    const operation = action.kind === 'aim' ? { kind: action.kind, target: aimTarget }
      : action.kind === 'fire' ? { kind: action.kind, distanceFeet: distance,
          attackDice: extraDie ? [firstDie, secondDie] : [firstDie], damageTotal: hit ? damageTotal : undefined,
          otherAdvantage, otherDisadvantage }
      : { kind: action.kind };
    if (await session.command('operateSiegeWeapon', {vehicleId: vehicle.id, weaponId: action.weaponId,
      availableCrew, actionAttested, operation}, expectedRevision, encounter.id)) await completed();
  }
</script>

{#if vehicles.length}
  <section class="vehicle-section" aria-labelledby={`vehicle-heading-${encounter.id}`}>
    <div class="cb-section-heading"><h4 id={`vehicle-heading-${encounter.id}`}>Veicoli</h4></div>
    <ul class="cb-list">
      {#each vehicles as row (row.id)}
        <li>
          <button type="button" class="shell-button vehicle-button" disabled={busy} onclick={() => open(row)}>
            <span>{row.name} <small>{sideLabels[row.disposition]}</small></span>
            <span>{row.hullHp}/{row.profile.hull.hitPoints} PF</span>
          </button>
        </li>
      {/each}
    </ul>
  </section>
{/if}

{#if vehicle}
  <CompanionDialog title={vehicle.name} wide busy={session.busy} onclose={close}>
    <CombatCommandStatus {session} onresolved={completed} />
    {#if action}
      <form class="cb-form" onsubmit={submit}>
        <h3 class="vehicle-form-title" tabindex="-1" bind:this={formTitle}>{actionLabels[action.kind]}</h3>
        {#if stale && !busy}<p class="shell-hint" role="status">L’incontro è cambiato. Riapri il comando per ricontrollare i dati.</p>{/if}
        <fieldset disabled={busy || stale}>
          {#if action.kind === 'damage'}
            {@const component = componentOf({vehicleId: vehicle.id, component: action.component})}
            <legend>Componenti di un solo evento</legend>
            {#if component}<p class="cb-dialog-context">{component.name}</p>{/if}
            {#each damageParts as part, index (part.id)}
              <div class="cb-fields damage-row">
                <div class="shell-field">
                  <label for={fieldPrefix + '-damage-type-' + part.id}>Tipo di danno {index + 1}</label>
                  <select id={fieldPrefix + '-damage-type-' + part.id} bind:value={part.type}>
                    {#each damageTypeKeys as key (key)}<option value={key}>{damageTypes[key]}</option>{/each}
                  </select>
                </div>
                <label class="shell-field">Danno finale {index + 1}
                  <input type="number" min="0" max="4294967295" step="1" inputmode="numeric" bind:value={part.amount} required />
                </label>
                {#if damageParts.length > 1}
                  <button type="button" class="shell-button shell-plain" aria-label={'Rimuovi componente ' + (index + 1)}
                    onclick={() => damageParts = damageParts.filter(row => row.id !== part.id)}>Rimuovi</button>
                {/if}
              </div>
            {/each}
            {#if duplicatedParts}<p class="shell-hint">Riunisci gli importi dello stesso tipo in un solo subtotale.</p>{/if}
            <button type="button" class="shell-button" disabled={damageParts.length >= damageTypeKeys.length} onclick={addDamage}>Aggiungi componente</button>
          {:else if weapon}
            <legend>{weaponName(action.weaponId)} · {weapon.crew} di equipaggio richiesti</legend>
            <label class="shell-field">Equipaggio disponibile
              <input type="number" min={weapon.crew} max="65535" step="1" inputmode="numeric" bind:value={availableCrew} required />
            </label>
            <label class="vehicle-check"><input type="checkbox" bind:checked={actionAttested} required /> È stata spesa un’azione ordinaria</label>
            {#if action.kind === 'aim'}
              <div class="shell-field">
                <label for={targetId}>Bersaglio</label>
                <select id={targetId} bind:value={targetKey} required>
                  <option value="">Scegli un componente</option>
                  {#each targets as row (row.key)}<option value={row.key}>{row.label}</option>{/each}
                </select>
              </div>
            {:else if action.kind === 'fire'}
              {#if aimed}<p class="cb-dialog-context">{aimed.name} · CA {aimed.armorClass}</p>{/if}
              <label class="shell-field">Distanza in piedi
                <input type="number" min="1" max={weapon.attack.longRangeFeet} step="1" inputmode="numeric" bind:value={distance} required />
              </label>
              <p class="shell-hint">Gittata {weapon.attack.normalRangeFeet}/{weapon.attack.longRangeFeet} ft · Attacco {signed(weapon.attack.modifier)}</p>
              <label class="vehicle-check"><input type="checkbox" bind:checked={otherAdvantage} /> Vantaggio attestato al tavolo</label>
              <label class="vehicle-check"><input type="checkbox" bind:checked={otherDisadvantage} /> Altro svantaggio attestato al tavolo</label>
              <div class="cb-fields">
                <label class="shell-field">{extraDie ? 'Primo d20 fisico' : 'd20 fisico'}
                  <input type="number" min="1" max="20" step="1" inputmode="numeric" bind:value={firstDie} required />
                </label>
                {#if extraDie}
                  <label class="shell-field">Secondo d20 fisico
                    <input type="number" min="1" max="20" step="1" inputmode="numeric" bind:value={secondDie} required />
                  </label>
                {/if}
              </div>
              {#if hit}
                <label class="shell-field">Totale dei dadi di danno
                  <input type="number" min="0" max="4294967295" step="1" inputmode="numeric" bind:value={damageTotal} required />
                </label>
                <p class="shell-hint">{damageLabel(weapon.attack)}{natural === 20 ? ' · Raddoppia i dadi per il critico' : ''}</p>
              {:else if hit === false}<p class="shell-hint" role="status">Il tiro manca il bersaglio.</p>{/if}
            {/if}
          {/if}
        </fieldset>
        <div class="cb-actions">
          <button type="button" class="shell-button" disabled={busy} onclick={backToVehicle}>Torna al veicolo</button>
          <button type="submit" class="shell-button shell-primary" disabled={!ready}>Conferma</button>
        </div>
      </form>
    {:else}
      {#if saved}<p role="status" class="shell-hint">{saved}</p>{/if}
      <section class="vehicle-part" aria-label="Scafo">
        <div class="cb-section-heading"><h3 tabindex="-1" bind:this={detailHeading}>Scafo</h3></div>
        <dl class="vehicle-points">
          <div><dt>PF</dt><dd>{vehicle.hullHp}/{vehicle.profile.hull.hitPoints}</dd></div>
          <div><dt>CA</dt><dd>{vehicle.profile.hull.armorClass}</dd></div>
          <div><dt>Soglia</dt><dd>{vehicle.profile.hull.damageThreshold}</dd></div>
          <div><dt>Equipaggio di riferimento</dt><dd>{vehicle.profile.crewComplement}</dd></div>
        </dl>
        <button type="button" class="shell-button" disabled={busy || !vehicle.hullHp}
          onclick={() => begin({kind:'damage', component:{kind:'hull'}})}>Danno allo scafo</button>
      </section>
      {#each Object.entries(vehicle.profile.siegeWeapons) as [id, spec] (id)}
        {@const state = vehicle.weapons[id]}
        <section class="vehicle-part" aria-label={weaponName(id)}>
          <div class="cb-section-heading"><h3>{weaponName(id)}</h3><span>{state.hp ? stageLabels[state.preparation.stage] : 'Fuori uso'}</span></div>
          <dl class="vehicle-points">
            <div><dt>PF</dt><dd>{state.hp}/{spec.hitPoints}</dd></div>
            <div><dt>CA</dt><dd>{spec.armorClass}</dd></div>
            <div><dt>Equipaggio richiesto</dt><dd>{spec.crew}</dd></div>
            <div><dt>Attacco</dt><dd>{signed(spec.attack.modifier)}</dd></div>
            <div><dt>Gittata</dt><dd>{spec.attack.normalRangeFeet}/{spec.attack.longRangeFeet} ft</dd></div>
            <div><dt>Danno</dt><dd>{damageLabel(spec.attack)}</dd></div>
          </dl>
          {#if state.preparation.stage === 'aimed'}
            <p class="cb-dialog-context">{componentOf(state.preparation.target)?.name ?? 'Bersaglio fuori uso'}</p>
          {/if}
          <div class="cb-actions vehicle-controls">
            <button type="button" class="shell-button" disabled={busy || !state.hp}
              onclick={() => begin({kind:'damage', component:{kind:'siegeWeapon', weaponId:id}})}>Danno all’arma</button>
            {#if state.preparation.stage === 'empty'}
              <button type="button" class="shell-button" disabled={busy || !state.hp} onclick={() => begin({kind:'load', weaponId:id})}>Carica</button>
            {:else}
              <button type="button" class="shell-button" disabled={busy || !state.hp || !targets.length}
                onclick={() => begin({kind:'aim', weaponId:id})}>{state.preparation.stage === 'aimed' ? 'Cambia bersaglio' : 'Mira'}</button>
              {#if state.preparation.stage === 'aimed'}
                <button type="button" class="shell-button shell-primary" disabled={busy || !state.hp || !componentOf(state.preparation.target)?.hp}
                  onclick={() => begin({kind:'fire', weaponId:id})}>Fai fuoco</button>
              {/if}
            {/if}
          </div>
        </section>
      {/each}
    {/if}
  </CompanionDialog>
{/if}

<style>
  .vehicle-section { margin-block: var(--space-4); }
  .vehicle-section ul { margin-block: var(--space-2) 0; }
  .vehicle-button { display: flex; justify-content: space-between; gap: var(--space-2); inline-size: 100%; text-align: start; }
  .vehicle-button small { margin-inline-start: var(--space-2); color: var(--muted); }
  .vehicle-button > :last-child, .vehicle-points dd { font-variant-numeric: tabular-nums; }
  .vehicle-part + .vehicle-part { border-block-start: 1px solid var(--border); margin-block-start: var(--space-4); padding-block-start: var(--space-4); }
  .vehicle-points { display: flex; flex-wrap: wrap; gap: var(--space-3) var(--space-4); margin-block: var(--space-3); }
  .vehicle-points dt { color: var(--muted); }
  .vehicle-points dd { margin: 0; color: var(--ink); }
  .vehicle-controls { margin-block-start: var(--space-3); }
  .vehicle-form-title { margin: 0; font-family: var(--heading); }
  .cb-form fieldset { display: grid; gap: var(--space-3); min-inline-size: 0; border: 0; padding: 0; margin: 0; }
  .cb-form legend { padding: 0; margin-block-end: var(--space-2); color: var(--muted); }
  .cb-form p { margin: 0; }
  .damage-row { align-items: end; }
  .vehicle-check { display: flex; align-items: start; gap: var(--space-2); }
</style>
