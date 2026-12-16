<script lang="ts">
  import CompanionDialog from '../game/runtime/CompanionDialog.svelte';
  import { ruleModes, type RuleMode } from '../game/hp-model';
  import Icon from '../ui/Icon.svelte';
  import CombatCommandStatus from './CombatCommandStatus.svelte';
  import { movementLabels, movementText, parseMovement } from './presentation';
  import type { AdditionalActionChoice, CombatParticipant, EconomyPool, MovementMode } from './model';
  import type { CombatSession } from './session.svelte';

  let { participant, session, isDm = false, onDialog }: {
    participant: CombatParticipant; session: CombatSession; isDm?: boolean; onDialog?: (open: boolean) => void;
  } = $props();
  let selected = $state<EconomyPool>();
  let configuring = $state(false);
  let metricInput = $state('');
  let quantity = $state<number | undefined>();
  let movementMode = $state<MovementMode>();
  let correctMovement = $state(false);
  let reason = $state('');
  let confirm = $state(false);
  let dash = $state(false);
  let dashMode = $state<MovementMode | ''>('');
  let actionChoice = $state<AdditionalActionChoice | ''>('');
  let viewMode = $state<RuleMode>('automatic');
  let extraKind = $state<EconomyPool['kind']>('capacity');
  let extraName = $state('');
  let extraSource = $state('');
  let restriction = $state('');
  let reset = $state<'startTurn' | 'encounter' | 'manual'>('startTurn');
  let maximum = $state<number | undefined>(1);
  let extraId = $state<string>();
  let editingRevision = $state<number>();
  const livePool = $derived(participant.economy?.pools.find(pool => pool.id === selected?.id));
  const movement = $derived(selected?.kind === 'movement');
  const creatureMovement = $derived(livePool?.movementModes !== undefined);
  const canRecordDash = $derived(livePool?.canDash === true);
  const actionChoices = $derived(livePool?.actionChoices);
  const actionLabels = {
    attackOnce: 'Un attacco', dash: 'Scatto', disengage: 'Disimpegno', dodge: 'Schivata',
    hide: 'Nascondersi', utilize: 'Utilizzo',
    weaponAttackOnce: 'Un attacco con arma', useObject: 'Usare un Oggetto',
  } satisfies Record<AdditionalActionChoice, string>;
  const validActionChoice = $derived(!!actionChoice && actionChoices?.includes(actionChoice));
  const dashOptions = $derived(participant.economy?.dashModes);
  const selectedDash = $derived(canRecordDash && (dash || validActionChoice && actionChoice === 'dash'));
  const liveDashMode = $derived(selectedDash ? dashOptions?.find(option => option.mode === dashMode) : undefined);
  const dashRestrictions = $derived(liveDashMode ? participant.economy?.dashRestrictions ?? [] : []);
  const correction = $derived(isDm && !validActionChoice && !selectedDash && (!creatureMovement || correctMovement));
  const liveMode = $derived(livePool?.movementModes?.find(option => option.mode === movementMode));
  const requiresConfirmation = $derived(participant.economy?.mode === 'assisted'
    || !!livePool?.restrictions?.length || !!liveMode?.restriction || !!liveDashMode?.restriction || dashRestrictions.length > 0);
  const remaining = $derived(creatureMovement ? liveMode?.remaining ?? 0 : livePool?.remaining ?? 0);
  const available = $derived(creatureMovement ? liveMode?.available === true : livePool?.available === true);
  const limit = $derived(correction ? creatureMovement ? 100_000 : livePool?.maximum ?? 0 : remaining);
  const amount = $derived(movement ? (correction && metricInput === '0' ? 0 : parseMovement(metricInput)) : quantity);
  const permissions = $derived(participant.economy?.canTrack && !session.busy && !session.uncertain);
  const close = () => { selected = undefined; configuring = false; onDialog?.(false); };

  $effect(() => {
    if (selected?.actionChoices && !livePool && !session.busy && !session.uncertain) close();
  });

  function counter(pool: EconomyPool) {
    if (pool.movementModes) return movementText(Math.max(0, ...pool.movementModes.map(option => option.remaining)));
    if (!isDm && pool.maximum === 0) return '—';
    if (pool.kind === 'movement') return movementText(pool.remaining);
    if (pool.maximum !== 1) return `${pool.remaining} / ${pool.maximum}`;
    if (pool.remaining === 0) return 'Usata';
    if (!isDm && !pool.available) return 'Al turno';
    return isDm ? 'Disponibile' : 'Pronta';
  }

  function select(pool: EconomyPool) {
    selected = pool;
    onDialog?.(true);
    quantity = isDm ? pool.used : 1;
    const candidate = pool.movementModes?.find(option => option.available);
    movementMode = candidate?.mode ?? pool.movementModes?.[0]?.mode;
    correctMovement = isDm && !candidate;
    metricInput = isDm && (!pool.movementModes || correctMovement) ? String(pool.used * 3 / 10) : '';
    reason = '';
    confirm = false;
    dash = false;
    dashMode = '';
    actionChoice = '';
    editingRevision = isDm ? session.view?.active?.revision : participant.economy?.revision;
  }

  function chooseDash(enabled: boolean) {
    dash = enabled;
    dashMode = enabled ? dashOptions?.[0]?.mode ?? '' : '';
    quantity = enabled || !isDm ? 1 : livePool?.used;
    confirm = false;
  }

  function chooseAction(choice: AdditionalActionChoice | '') {
    actionChoice = choice;
    dashMode = choice === 'dash' ? dashOptions?.[0]?.mode ?? '' : '';
    quantity = choice || !isDm ? 1 : livePool?.used;
    confirm = false;
  }

  function configure() {
    configuring = true;
    editingRevision = session.view?.active?.revision;
    reason = '';
    viewMode = participant.economy?.mode ?? 'automatic';
    editCapacity();
  }

  function editCapacity(pool?: EconomyPool) {
    extraId = pool?.id;
    extraKind = pool?.kind ?? 'capacity';
    extraName = pool?.label ?? '';
    extraSource = pool?.source ?? '';
    restriction = pool?.restrictions?.join('\n') ?? '';
    maximum = pool?.maximum ?? 1;
    reset = pool?.reset ?? 'startTurn';
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!selected || !livePool || amount === undefined) return;
    if (await session.command('economy', {
      participantId: participant.id,
      poolId: selected.id,
      operation: correction ? 'correct' : 'spend',
      movementMode: creatureMovement && !correction ? movementMode : undefined,
      dashMode: selectedDash && dashOptions ? liveDashMode?.mode ?? 'atTable' : undefined,
      amount,
      reason: reason.trim() || undefined,
      confirm: confirm || undefined,
      choice: validActionChoice ? actionChoice : selectedDash ? 'dash' : undefined,
    }, editingRevision)) close();
  }

  async function saveCapacity(event: Event, remove = false) {
    event.preventDefault();
    if (!reason.trim()) return;
    const existing = (participant.economy?.pools ?? []).filter(pool => pool.reset).map(pool => ({
      id: pool.id, kind: pool.kind, label: pool.label, maximum: pool.maximum,
      source: pool.source, restrictions: pool.restrictions, reset: pool.reset,
    }));
    const pools = existing.filter(pool => pool.id !== extraId);
    if (!remove && extraName.trim()) {
      pools.push({
        id: extraId ?? `capacita-${Date.now().toString(36)}`,
        kind: extraKind,
        label: extraName.trim(),
        maximum: maximum ?? 1,
        source: extraSource.trim() || undefined,
        restrictions: restriction.split('\n').map(line => line.trim()).filter(Boolean),
        reset,
      });
    }
    if (await session.command('configureEconomy', {
      participantId: participant.id, mode: viewMode, pools, reason: reason.trim(),
    }, editingRevision)) close();
  }
</script>

{#if participant.economy}
  <ul class="turn-pools" data-action-revision={participant.economy.revision} aria-label={'Disponibilità di ' + participant.name}>
    {#each participant.economy.pools as pool (pool.id)}
      {@const poolAvailable = pool.movementModes ? pool.movementModes.some(option => option.available) : pool.available && pool.remaining > 0}
      <li>
        <button class="shell-button" type="button" disabled={!(isDm || permissions && poolAvailable) || session.busy || session.uncertain}
          aria-label={pool.label + ' di ' + participant.name + ' · ' + (pool.kind === 'movement' ? counter(pool) : pool.remaining + ' di ' + pool.maximum)}
          onclick={() => select(pool)}>
          <span>{pool.label}</span>
          <strong>{counter(pool)}</strong>
        </button>
      </li>
    {/each}
  </ul>
  {#if participant.economy.restrictions?.length}
    <p class="shell-hint">{participant.economy.restrictions.join(' · ')}</p>
  {/if}
  {#if isDm}
    <button class="shell-button shell-plain" type="button" disabled={session.busy || session.uncertain} onclick={configure}>
      <Icon name="plus" size={16} /> Configura disponibilità
    </button>
  {/if}
{/if}

{#if selected && livePool && !configuring}
  <CompanionDialog title={correction ? 'Correggi ' + livePool.label.toLowerCase() : 'Registra ' + livePool.label.toLowerCase()} busy={session.busy} onclose={close}>
    <CombatCommandStatus {session} onresolved={close} />
    <form class="cb-form" onsubmit={submit}>
      <p class="cb-dialog-context">{participant.name} · {movement ? movementText(correction ? livePool.used : remaining) : livePool.remaining + ' / ' + livePool.maximum} {movement && correction ? 'registrati' : 'disponibili'}</p>
      {#if isDm && creatureMovement && livePool.movementModes?.length}
        <label class="cb-check"><input type="checkbox" bind:checked={correctMovement} onchange={({ currentTarget }) => {
          metricInput = currentTarget.checked ? String(livePool.used * 3 / 10) : '';
        }} /> Correggi il totale del turno</label>
      {/if}
      {#if creatureMovement && !correction}
        <label class="shell-field">Modalità di movimento
          <select required bind:value={movementMode} onchange={() => { confirm = false; }}>
            {#each livePool.movementModes ?? [] as option (option.mode)}
              <option value={option.mode} disabled={!option.available}>{movementLabels[option.mode]} · {movementText(option.remaining)}{option.dashBonusAtTable ? ' · Scatto al tavolo' : ''}</option>
            {/each}
          </select>
        </label>
      {/if}
      {#if livePool.options?.length}<p class="shell-hint">{livePool.options.join(' · ')}</p>{/if}
      {#if actionChoices}
        <label class="shell-field">Uso dell’azione aggiuntiva
          <select value={actionChoice} required={!isDm} onchange={({ currentTarget }) => chooseAction(currentTarget.value as AdditionalActionChoice | '')}>
            <option value="">{isDm ? 'Correggi il conteggio' : 'Scegli un uso'}</option>
            {#each actionChoices as choice (choice)}
              <option value={choice}>{actionLabels[choice]}</option>
            {/each}
          </select>
        </label>
      {:else if canRecordDash}
        <label class="cb-check"><input type="checkbox" checked={dash} onchange={({ currentTarget }) => chooseDash(currentTarget.checked)} /> Registra uno Scatto</label>
      {/if}
      {#if selectedDash && dashOptions}
        <label class="shell-field">Velocità per questo Scatto
          <select bind:value={dashMode} onchange={() => { confirm = false; }}>
            {#each dashOptions as option (option.mode)}
              <option value={option.mode}>{movementLabels[option.mode]} · {movementText(option.feet)}</option>
            {/each}
            <option value="">Determina la quota al tavolo</option>
          </select>
        </label>
        {#if dashMode && !liveDashMode}<p class="shell-hint" role="status">La velocità selezionata non è più disponibile.</p>{/if}
      {/if}
      {#if livePool.source}<p class="shell-hint">{livePool.source}</p>{/if}
      {#if livePool.restrictions?.length || !correction && liveMode?.restriction || liveDashMode?.restriction || dashRestrictions.length}
        <ul class="cb-restrictions">
          {#each livePool.restrictions ?? [] as item}<li>{item}</li>{/each}
          {#if !correction && liveMode?.restriction}<li>{liveMode.restriction}</li>{/if}
          {#each dashRestrictions as item}<li>{item}</li>{/each}
          {#if liveDashMode?.restriction}<li>{liveDashMode.restriction}</li>{/if}
        </ul>
      {/if}
      {#if movement}
        <label class="shell-field">{creatureMovement ? 'Metri di movimento spesi' : 'Metri percorsi'} <input required inputmode="decimal" bind:value={metricInput} /></label>
        {#if metricInput && amount === undefined}<p class="shell-hint">Indica una distanza equivalente a piedi interi (1 piede = 0,3 m).</p>{/if}
      {:else if !validActionChoice && !(selectedDash && dashOptions) && (isDm || livePool.maximum > 1)}
        <label class="shell-field">{isDm ? 'Quantità utilizzata' : 'Quantità'}
          <input required type="number" min={isDm ? 0 : 1} max={isDm ? livePool.maximum : livePool.remaining} step="1" bind:value={quantity} />
        </label>
      {/if}
      {#if correction}
        <label class="shell-field">Motivazione <input required maxlength="200" bind:value={reason} /></label>
      {:else if requiresConfirmation}
        <label class="cb-check"><input type="checkbox" bind:checked={confirm} /> Confermo che l’utilizzo rispetta la regola al tavolo</label>
      {/if}
      {#if !correction && !available}<p class="shell-hint" role="status">L’utilizzo non è disponibile in questa finestra del turno.</p>{/if}
      <button class="shell-button shell-primary" disabled={session.busy || session.uncertain || amount === undefined || !correction && !available
        || !!(actionChoices && !correction && !validActionChoice)
        || !!(selectedDash && dashMode && !liveDashMode)
        || amount > limit
        || (correction ? !reason.trim() : requiresConfirmation && !confirm)}>
        {correction ? 'Salva correzione' : 'Registra utilizzo'}
      </button>
    </form>
  </CompanionDialog>
{:else if configuring}
  <CompanionDialog title="Disponibilità del turno" busy={session.busy} onclose={close}>
    <CombatCommandStatus {session} onresolved={close} />
    <form class="cb-form" onsubmit={saveCapacity}>
      <p class="cb-dialog-context">{participant.name}</p>
      <label class="shell-field">Modalità
        <select bind:value={viewMode}>{#each Object.entries(ruleModes) as [key, label]}<option value={key}>{label}</option>{/each}</select>
      </label>
      {#if participant.economy?.pools.some(pool => pool.reset)}
        <label class="shell-field">Disponibilità aggiuntiva
          <select value={extraId ?? ''} onchange={({ currentTarget }) => editCapacity(participant.economy?.pools.find(pool => pool.id === currentTarget.value))}>
            <option value="">Nuova disponibilità</option>
            {#each participant.economy?.pools.filter(pool => pool.reset) ?? [] as pool (pool.id)}<option value={pool.id}>{pool.label}</option>{/each}
          </select>
        </label>
      {/if}
      <label class="shell-field">Nome della capacità <input maxlength="80" bind:value={extraName} /></label>
      {#if extraName.trim()}
        <div class="cb-fields">
          <label class="shell-field">Tipo
            <select bind:value={extraKind}><option value="capacity">Capacità</option><option value="action">Azione</option><option value="bonusAction">Bonus</option><option value="reaction">Reazione</option><option value="movement">Movimento</option></select>
          </label>
          <label class="shell-field">{extraKind === 'movement' ? 'Piedi' : 'Massimo'} <input required type="number" min="1" max="600" bind:value={maximum} /></label>
          <label class="shell-field">Ripristino
            <select bind:value={reset}><option value="startTurn">Inizio del turno</option><option value="encounter">Inizio dell’incontro</option><option value="manual">Manuale</option></select>
          </label>
          <label class="shell-field">Fonte <input maxlength="160" bind:value={extraSource} /></label>
          <label class="shell-field cb-span">Restrizioni (una per riga) <textarea rows="2" maxlength="400" bind:value={restriction}></textarea></label>
        </div>
      {/if}
      <label class="shell-field">Motivazione <input required maxlength="200" bind:value={reason} /></label>
      <div class="cb-actions">
        <button class="shell-button shell-primary" disabled={session.busy || session.uncertain || !reason.trim()}>Salva disponibilità</button>
        {#if extraId}<button type="button" class="shell-button shell-danger" disabled={session.busy || session.uncertain || !reason.trim()}
          onclick={event => saveCapacity(event, true)}>Rimuovi capacità</button>{/if}
      </div>
    </form>
  </CompanionDialog>
{/if}

<style>
  .turn-pools { display: grid; grid-template-columns: repeat(auto-fit,minmax(min(100%, 7rem), 1fr)); gap: .25rem; padding: 0; margin: 0; list-style: none; }
  .turn-pools li { min-width: 0; }
  .turn-pools button { display: block; width: 100%; padding-inline: .35rem; padding-block: .4rem; overflow-wrap: anywhere; }
  .turn-pools button span, .turn-pools button strong { display: block; }
  .turn-pools button span { color: var(--muted); font-size: .79rem; }
  .turn-pools button strong { font-variant-numeric: tabular-nums; }
  .turn-pools button:not(:disabled) strong { color: var(--accent); }
  @media (max-width: 520px) {
    .turn-pools { grid-template-columns: repeat(auto-fit, minmax(min(100%, 4.65rem), 1fr)); }
    .turn-pools button span { font-size: .72rem; }
    .turn-pools button strong { font-size: .81rem; }
  }
</style>
