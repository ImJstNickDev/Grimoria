<script lang="ts">
  import { getNarrativeDrafts } from './drafts';
  import { abilityLabels, skillLabels } from '../builder/labels';
  import Audience from './Audience.svelte';
  import AttackContextFields from './AttackContextFields.svelte';
  import NoticeFields from './NoticeFields.svelte';
  import RollResponse from './RollResponse.svelte';
  import ToolReference, { toolCheck as exactToolCheck, type ToolOption } from './ToolReference.svelte';
  import { commandWriter, message, read } from './api';
  import { defaultNotice, type Person, type Target, type Page } from './model';
  import { rollTypes, advantages, missileAttractionReady, redirectReady, vehicleSourceKey, vehicleTerrains, type VehicleOptions, type VehicleSelection, type VehicleTerrain, type AttackCircumstances, type AttackTarget, type RollKind, type Roll } from './rolls';
  let {
    campaignId,
    epoch,
    people = [],
    isDm,
    answered = false,
    hideEmpty = false,
    revision,
    onUpdate,
  }: {
    campaignId: string;
    epoch: string;
    people?: Person[];
    isDm: boolean;
    answered?: boolean;
    hideEmpty?: boolean;
    revision: number;
    onUpdate: () => void;
  } = $props();
  const drafts = getNarrativeDrafts(),
    saved = drafts.roll;
  let targets = $state<Target[]>(saved?.targets ?? []),
    kind = $state<RollKind>(saved?.kind ?? 'skill'),
    ability = $state(saved?.ability ?? 'dex'),
    skill = $state(saved?.skill ?? 'perception');
  let label = $state(saved?.label ?? ''),
    instructions = $state(saved?.instructions ?? ''),
    mode = $state<keyof typeof advantages>(saved?.mode ?? 'normal'),
    dc = $state<number | undefined>(saved?.dc),
    publicDc = $state(saved?.publicDc ?? false),
    deadline = $state(saved?.deadline ?? ''),
    adjustment = $state(saved?.adjustment ?? 0),
    notice = $state(saved?.notice ?? defaultNotice());
  let helpCheck = $state<'task' | 'tool'>(saved?.helpCheck ?? 'task');
  let helpTask = $state(saved?.helpTask ?? '');
  let helpTool = $state(saved?.helpTool ?? '');
  let selectedTool = $state.raw<ToolOption | undefined>(saved?.selectedTool);
  let vehicle = $state.raw<VehicleSelection | undefined>(
    saved?.vehicle ? { ...saved.vehicle, confirmedSessionId: undefined } : undefined,
  );
  let vehicleOptions = $state.raw<VehicleOptions>();
  let vehicleError = $state(false);
  let vehicleLoading = $state(false);
  let vehicleRefresh = $state(0);
  let attackTarget = $state<AttackTarget | undefined>(saved?.attackTarget);
  let attackCircumstances = $state<AttackCircumstances>(saved?.attackCircumstances ?? {});
  let rolls = $state<Roll[]>([]),
    next = $state<string | null>(null),
    cursor = $state(''),
    previous = $state<string[]>([]),
    local = $state(0),
    open = $state(saved?.open ?? false),
    busy = $state(false),
    failed = $state(''),
    sent = $state(''),
    listError = $state('');
  $effect(() => {
    if (isDm)
      drafts.roll = {
        targets: $state.snapshot(targets),
        kind,
        ability,
        skill,
        label,
        instructions,
        mode,
        dc,
        publicDc,
        deadline,
        adjustment,
        helpCheck,
        helpTask,
        helpTool,
        selectedTool,
        vehicle,
        attackTarget: $state.snapshot(attackTarget),
        attackCircumstances: $state.snapshot(attackCircumstances),
        notice: $state.snapshot(notice),
        open,
      };
  });
  const write = commandWriter();
  const abilityCheck = $derived(kind === 'skill' || kind === 'ability');
  const vehicleSource = $derived(vehicleOptions?.sources.find(option => vehicleSourceKey(option.source) === vehicle?.key));
  const vehicleConfirmed = $derived(vehicle?.confirmedSessionId !== undefined
    && vehicle.confirmedSessionId === vehicleOptions?.sessionId);
  const vehicleControl = $derived(abilityCheck && !vehicleLoading && vehicleSource && vehicle?.terrain
    && vehicleSource.terrains.includes(vehicle.terrain) && vehicleConfirmed
    ? { source: vehicleSource.source, terrain: vehicle.terrain, confirmDifficult: true }
    : undefined);
  $effect(() => {
    if (!isDm || !open || !abilityCheck) return;
    void revision;
    void vehicleRefresh;
    const controller = new AbortController();
    vehicleLoading = true;
    vehicleError = false;
    read<VehicleOptions>(campaignId, '/rolls/vehicle-options', controller.signal)
      .then(result => {
        if (controller.signal.aborted) return;
        const selection = vehicle;
        if (selection?.confirmedSessionId !== undefined && (selection.confirmedSessionId !== result.sessionId
          || !result.sources.some(option => vehicleSourceKey(option.source) === selection.key
            && selection.terrain && option.terrains.includes(selection.terrain)))) {
          vehicle = { ...selection, confirmedSessionId: undefined };
        }
        vehicleOptions = result;
        vehicleLoading = false;
      })
      .catch(() => {
        if (controller.signal.aborted) return;
        vehicleOptions = undefined;
        vehicleLoading = false;
        vehicleError = true;
      });
    return () => controller.abort();
  });
  const toolCheck = $derived(kind === 'custom' || (abilityCheck && helpCheck === 'tool'));
  const stat = $derived(
    kind === 'skill'
      ? 'skill.' + skill
      : kind === 'save'
        ? 'saving-throw.' + ability
        : kind === 'ability'
          ? 'ability.' + ability + '.modifier'
          : kind === 'initiative'
            ? 'initiative'
            : null,
  );
  $effect(() => {
    void revision;
    void local;
    const ctl = new AbortController(),
      params = new URLSearchParams({ limit: '30' });
    if (cursor) params.set('before', cursor);
    if (!isDm) params.set(answered ? 'answered' : 'pending', 'true');
    listError = '';
    read<Page<Roll>>(campaignId, '/rolls?' + params, ctl.signal)
      .then((result) => {
        if (!ctl.signal.aborted) {
          rolls = result.items;
          next = result.nextCursor;
        }
      })
      .catch((e) => {
        if (!ctl.signal.aborted) {
          rolls = [];
          listError = message(e);
        }
      });
    return () => ctl.abort();
  });
  $effect(() => {
    const deadlines = rolls
      .filter((r) => r.deadline && r.recipients.some((p) => p.status === 'pending'))
      .map((r) => new Date(r.deadline!).getTime());
    if (!deadlines.length) return;
    const until = Math.max(500, Math.min(...deadlines) - Date.now() + 150);
    const timer = setTimeout(() => local++, Math.min(until, 2147483647));
    return () => clearTimeout(timer);
  });
  const ready = $derived(Boolean(label.trim() && (!abilityCheck || !vehicle || vehicleControl) && (kind === 'attack'
    ? targets.length === 1 && targets[0].characterId && attackTarget
      && (!attackCircumstances.weaponUse || attackCircumstances.weaponUse.held)
      && (!attackCircumstances.weaponUse?.grip || attackCircumstances.weaponUse.grip.hands)
      && (!attackCircumstances.weaponGrip || attackCircumstances.weaponGrip.grip.hands)
      && redirectReady(attackCircumstances.redirect)
      && missileAttractionReady(attackCircumstances.missileAttraction)
    : targets.length)));
  function selectAttacker(characterId: string) {
    const person = people.find(candidate => candidate.characterId === characterId);
    targets = person ? [{ characterId: person.characterId, accountId: person.accountId }] : [];
    attackCircumstances.weaponUse = undefined;
    attackCircumstances.weaponGrip = undefined;
    attackCircumstances.redirect = undefined;
  }
  async function create() {
    if (!ready || busy) return;
    failed = '';
    sent = '';
    busy = true;
    try {
      await write(campaignId, '/rolls', 'POST', epoch, {
        kind,
        stat,
        label: label.trim(),
        instructions,
        mode,
        dc: kind === 'attack' ? null : dc ?? null,
        publicDc: kind !== 'attack' && dc != null && publicDc,
        helpContext: toolCheck && abilityCheck && selectedTool ? exactToolCheck(selectedTool)
          : toolCheck && helpTool.trim() ? { kind: 'tool', tool: helpTool.trim() }
          : abilityCheck && !toolCheck && helpTask.trim() ? { kind: 'task', task: helpTask.trim() } : undefined,
        vehicleControl,
        expectedSessionId: vehicleControl ? vehicleOptions?.sessionId : undefined,
        attackContext: kind === 'attack' && attackTarget ? { ...attackCircumstances, target: attackTarget } : undefined,
        deadline: deadline ? new Date(deadline).toISOString() : null,
        adjustment,
        recipients: targets.map((r) => r.characterId),
        notice,
      });
      sent = 'Richiesta inviata.';
      open = false;
      label = '';
      instructions = '';
      targets = [];
      attackTarget = undefined;
      helpTask = '';
      helpTool = '';
      selectedTool = undefined;
      vehicle = undefined;
      attackCircumstances = {};
      cursor = '';
      previous = [];
      updated();
    } catch (e) {
      failed = message(e);
      if (vehicleControl) vehicleRefresh++;
    } finally {
      busy = false;
    }
  }
  function updated() {
    local++;
    onUpdate();
  }
</script>

<section class="n-rolls" hidden={hideEmpty && !rolls.length && !listError}>
  {#if !answered}<header class="n-heading">
      <h3>{isDm ? 'Richieste di tiri fisici' : 'Richieste pendenti'}</h3>
      {#if isDm}<button type="button" class="n-primary" aria-expanded={open} onclick={() => (open = !open)}>
          {open ? 'Chiudi compositore' : 'Nuova richiesta'}
        </button>{/if}
    </header>{/if}
  {#if isDm && open}
    <form
      class="n-roll-form"
      class:attack-form={kind === 'attack'}
      onsubmit={(e) => {
        e.preventDefault();
        void create();
      }}
      data-pwa-update-blocked={label || instructions ? '' : undefined}
    >
      <fieldset class="n-stack" disabled={busy}>
        <label>
          Tipo di tiro<select value={kind} onchange={event => {
            kind = event.currentTarget.value as RollKind;
            if (kind === 'attack' && targets.length !== 1) targets = [];
          }}>
            {#each Object.entries(rollTypes) as [key, title]}<option value={key}>{title}</option>{/each}
          </select>
        </label>
        {#if kind === 'attack'}
          <label>
            Chi tira
            <select required value={targets[0]?.characterId ?? ''} onchange={event => selectAttacker(event.currentTarget.value)}>
              <option value="">Seleziona un personaggio</option>
              {#each people.filter(person => person.characterId) as person (person.characterId)}
                <option value={person.characterId}>{person.name}</option>
              {/each}
            </select>
          </label>
          <AttackContextFields {campaignId} {people} attackerId={targets[0]?.characterId}
            bind:target={attackTarget} bind:circumstances={attackCircumstances} />
        {:else}<Audience {people} bind:targets charactersOnly />{/if}
      </fieldset>
      <fieldset class="n-stack" disabled={busy}>
        {#if kind === 'skill'}
          <label>
            Abilità<select bind:value={skill}>
              {#each skillLabels as [key, , title]}<option value={key}>{title}</option>{/each}
            </select>
          </label>
        {:else if kind === 'ability' || kind === 'save'}
          <label>
            Caratteristica<select bind:value={ability}>
              {#each Object.entries(abilityLabels) as [key, title]}<option value={key}>{title}</option>{/each}
            </select>
          </label>
        {/if}
        {#if abilityCheck}
          <label>Contesto per Aiutare<select bind:value={helpCheck}>
            <option value="task">Compito</option>
            <option value="tool">Strumento</option>
          </select></label>
        {/if}
        {#if toolCheck}
          {#if abilityCheck}<ToolReference {campaignId} bind:selected={selectedTool} />{/if}
          {#if !abilityCheck || !selectedTool}
            <label>Strumento usato nella prova (facoltativo)<input maxlength="125" bind:value={helpTool} /></label>
          {/if}
        {:else if abilityCheck}
          <label>Compito favorito da Aiutare (facoltativo)<input maxlength="140" bind:value={helpTask} /></label>
        {/if}
        {#if abilityCheck && (vehicleOptions?.sources.length || vehicle || vehicleError)}
          <label>Controllo del veicolo (facoltativo)
            <select value={vehicle?.key ?? ''} onchange={event => {
              const key = event.currentTarget.value;
              vehicle = key ? { key } : undefined;
            }}>
              <option value="">Nessuna fonte</option>
              {#if vehicle && !vehicleSource}<option value={vehicle.key} disabled>Fonte non disponibile</option>{/if}
              {#each vehicleOptions?.sources ?? [] as option (vehicleSourceKey(option.source))}
                <option value={vehicleSourceKey(option.source)}>{option.name} · {option.manual}</option>
              {/each}
            </select>
          </label>
          {#if vehicle && vehicleSource}
            <label>Terreno
              <select value={vehicle.terrain ?? ''} onchange={event => {
                if (vehicle) vehicle = { key: vehicle.key, terrain: (event.currentTarget.value || undefined) as VehicleTerrain | undefined };
              }}>
                <option value="">Scegli il terreno</option>
                {#each vehicleSource.terrains as terrain (terrain)}
                  <option value={terrain}>{vehicleTerrains[terrain]}</option>
                {/each}
              </select>
            </label>
            <label class="n-check">
              <input type="checkbox" checked={vehicleConfirmed} disabled={!vehicle.terrain || vehicleLoading}
                onchange={event => {
                  if (vehicle) vehicle = { ...vehicle, confirmedSessionId: event.currentTarget.checked ? vehicleOptions?.sessionId : undefined };
                }} />
              Confermo le circostanze difficili
            </label>
          {/if}
          {#if vehicleError}<p class="shell-hint" role="status">Fonti per il controllo dei veicoli non disponibili.</p>{/if}
        {/if}
        <label>Titolo della richiesta<input required maxlength="160" bind:value={label} /></label>
        <label>Istruzioni<textarea rows="3" maxlength="4000" bind:value={instructions}></textarea></label>
        <div class="n-fields">
          <label>
            {kind === 'attack' ? 'Modalità del tiro' : 'Modalità'}<select bind:value={mode}>
              {#each Object.entries(advantages) as [key, title]}<option value={key}>{title}</option>{/each}
            </select>
          </label>
          <label>{kind === 'attack' ? 'Modificatore del tiro al tavolo' : 'Modificatore aggiuntivo'}
            <input type="number" step="1" required bind:value={adjustment} />
          </label>
        </div>
        <div class="n-fields">
          {#if kind !== 'attack'}<label>Classe difficoltà (facoltativa)<input type="number" step="1" bind:value={dc} /></label>{/if}
          <label>Scadenza (facoltativa)<input type="datetime-local" bind:value={deadline} /></label>
        </div>
        {#if kind !== 'attack'}<label class="n-check">
          <input type="checkbox" disabled={dc == null} bind:checked={publicDc} />Mostra la CD ai destinatari
        </label>{/if}
        <NoticeFields bind:value={notice} />
        <div class="n-actions">
          <button type="submit" class="n-primary" disabled={!ready}>
            Invia richiesta
          </button>
        </div>
        {#if failed}<p class="campaign-problem" role="alert">{failed}</p>{/if}
      </fieldset>
    </form>
  {/if}
  {#if sent}<p role="status">{sent}</p>{/if}
  {#each rolls.filter((r) => isDm || r.recipients.some((v) => v.status === (answered ? 'answered' : 'pending'))) as roll (roll.id)}
    <RollResponse {campaignId} {epoch} {roll} {isDm} onUpdate={updated} />
  {:else}{#if !listError}<p class="n-empty">
        Nessuna richiesta {isDm ? 'registrata' : answered ? 'con risposta' : 'in attesa di risposta'}.
      </p>{/if}{/each}
  {#if listError}<p class="campaign-problem" role="alert">{listError}</p>{/if}
  {#if previous.length || next}<nav class="n-actions" aria-label="Pagine delle richieste">
      <button
        type="button"
        disabled={!previous.length}
        onclick={() => {
          cursor = previous.at(-1) ?? '';
          previous = previous.slice(0, -1);
        }}
      >
        Precedente
      </button><button
        type="button"
        disabled={!next}
        onclick={() => {
          previous = [...previous, cursor];
          cursor = next ?? '';
        }}
      >
        Successiva
      </button>
    </nav>{/if}
</section>

<style>
  .attack-form {
    max-inline-size: 64rem;
    grid-template-columns: minmax(13rem, 0.95fr) minmax(20rem, 1.65fr);
    column-gap: clamp(1.5rem, 4vw, 3rem);
  }
  @media (max-width: 48rem) {
    .attack-form { grid-template-columns: minmax(0, 1fr); }
  }
</style>
