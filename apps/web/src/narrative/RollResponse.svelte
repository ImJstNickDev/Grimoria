<script lang="ts">
  import Icon from '../ui/Icon.svelte';
  import { abilityLabels, skillLabels } from '../builder/labels';
  import { getNarrativeDrafts } from './drafts';
  import { campaignDate } from '../campaigns/api';
  import { signed } from '../game/runtime/model';
  import NumberKeypad from '../game/runtime/NumberKeypad.svelte';
  import { api } from '../ui/api';
  import { observeReading } from './reading';
  import { commandWriter, message, narrativePath } from './api';
  import { advantages, rollTypes, type Roll, type RollPerson } from './rolls';
  let {
    campaignId,
    epoch,
    roll,
    isDm,
    onUpdate,
  }: { campaignId: string; epoch: string; roll: Roll; isDm: boolean; onUpdate: () => void } = $props();
  let active = $state(''),
    value = $state<number>(),
    busy = $state(false),
    error = $state(''),
    status = $state('');
  let article = $state<HTMLElement>();
  $effect(() => {
    const node = article,
      request = roll,
      id = campaignId;
    if (!node || isDm || !request.recipients.some((r) => !r.readAt)) return;
    return observeReading(
      node,
      () => api(narrativePath(id) + '/rolls/' + request.id + '/receipt', { method: 'PUT', body: {} }),
      (e) => (error = message(e)),
    );
  });
  const drafts = getNarrativeDrafts();
  // Two surfaces can show the same request. Store only explicitly typed input.
  function edit(r: RollPerson) {
    active = r.characterId;
    value = isDm ? (r.total ?? undefined) : undefined;
    error = '';
    status = '';
    const saved = drafts.totals.get(roll.id);
    if (saved?.active === r.characterId) value = saved.value;
    drafts.totals.set(roll.id, { active, value });
  }
  function changeValue(n: number | undefined) {
    value = n;
    drafts.totals.set(roll.id, { active, value });
  }
  function clear() {
    drafts.totals.delete(roll.id);
    active = '';
    value = undefined;
  }
  $effect(() => {
    const saved = drafts.totals.get(roll.id);
    active = saved?.active ?? '';
    value = saved?.value;
  });
  const write = commandWriter();
  const statName = $derived.by(() => {
    if (!roll.stat) return '';
    const key = roll.stat.split('.')[1];
    if (roll.kind === 'skill') return skillLabels.find(([id]) => id === key)?.[2] ?? '';
    if ((roll.kind === 'ability' || roll.kind === 'save') && Object.hasOwn(abilityLabels, key))
      return abilityLabels[key as keyof typeof abilityLabels];
    return '';
  });
  const states = {
    pending: 'In attesa',
    answered: 'Risposta registrata',
    cancelled: 'Annullata',
    expired: 'Scaduta',
  };
  async function submit(action: 'answer' | 'correct' | 'cancel' | 'confirmFailure' | 'resolveEffectSave', r: RollPerson,
      concentrationOutcome?: 'retained' | 'lost') {
    const total = concentrationOutcome && active !== r.characterId ? r.total : value;
    const needsTotal = action === 'answer' || action === 'correct';
    if (busy || (needsTotal && !Number.isSafeInteger(total))) return;
    if (action === 'cancel' && !window.confirm('Annullare la richiesta per ' + r.name + '?')) return;
    busy = true;
    error = '';
    status = '';
    try {
      await write(campaignId, '/rolls/' + roll.id + '/' + r.characterId, 'PUT', epoch, {
        expectedRevision: r.revision,
        action,
        total: needsTotal ? total : undefined,
        concentrationOutcome,
      });
      clear();
      status = action === 'cancel' ? 'Richiesta annullata.'
        : action === 'confirmFailure' ? 'Fallimento automatico registrato.'
        : action === 'resolveEffectSave' ? 'Esito del tiro salvezza confermato.' : 'Totale registrato.';
      onUpdate();
    } catch (e) {
      error = message(e);
      onUpdate();
    } finally {
      busy = false;
    }
  }
</script>

<article class="n-roll" class:n-initiative={roll.kind === 'initiative'} bind:this={article}>
  <header>
    <span class="n-meta n-roll-type">
      <Icon name="hit-die-d12" size={22} />{rollTypes[roll.kind]}{statName ? ' · ' + statName : ''}
    </span>
    <h3>{roll.label}</h3>
  </header>
  {#if roll.instructions}<p class="n-prose n-plain">{roll.instructions}</p>{/if}
  <p class="n-roll-mode">
    {#if roll.recipients.every(r => !r.mode)}{advantages[roll.mode]}{/if}{roll.dc != null ? ' · CD ' + roll.dc : ''}{roll.deadline
      ? ' · Scade ' + campaignDate.format(new Date(roll.deadline))
      : ''}
  </p>
  {#each roll.recipients as r (r.characterId)}
    <div class="n-roll-recipient">
      {#if isDm}<strong>{r.name}</strong>{/if}
      <p>{states[r.status]}{r.total != null ? ' · Totale ' + r.total : ''}</p>
      {#if roll.recipients.some(person => person.mode)}<small>{advantages[r.mode ?? roll.mode]}</small>{/if}
      {#if r.concentrationOutcome}<small>{r.concentrationOutcome === 'retained'
        ? 'Concentrazione mantenuta' : 'Concentrazione interrotta'}</small>{/if}
      {#if isDm && r.concentrationTrigger === 'environment'}<small>Evento ambientale</small>{/if}
      {#if r.effectSaveOutcome}<small>{r.effectSaveOutcome === 'ended'
        ? 'Effetto terminato' : 'Effetto ancora attivo'}</small>{/if}
      {#if r.canResolveEffectSave && active !== r.characterId}
        <div class="n-actions">
          <button type="button" class="n-primary" disabled={busy}
            onclick={() => submit('resolveEffectSave', r)}>Conferma esito del tiro salvezza</button>
        </div>
      {/if}
      {#if r.automaticFailure && (r.status === 'pending' || r.status === 'answered')}
        <small>{r.canConfirmAutomaticFailure || (r.status === 'answered' && r.total === null)
          ? 'Fallimento automatico'
          : 'La condizione causa un fallimento automatico. Consulta Il Dungeon Master.'}</small>
      {/if}
      {#if isDm && r.status === 'answered' && r.concentrationActive && active !== r.characterId}
        <div class="n-actions">
          <button type="button" disabled={busy} onclick={() => submit('correct', r, 'retained')}>Mantieni la concentrazione</button>
          <button type="button" disabled={busy} onclick={() => submit('correct', r, 'lost')}>Interrompi la concentrazione</button>
        </div>
      {/if}
      {#if isDm && r.status === 'pending'}<small>
          {r.readAt ? 'Aperta' : r.deliveredAt ? 'Consegnata' : 'Inviata'}
        </small>{/if}
      <div class="n-roll-modifier">
        Modificatore {#if r.modifier == null}da verificare al tavolo{:else}<strong>
            {signed(r.modifier)}
          </strong>{/if}
        {#each r.bonusDice ?? [] as die}
          <strong>{die.sign === 'subtract' ? '−' : '+'}{die.count}d{die.sides}</strong>
        {/each}
      </div>
      {#if isDm && typeof r.suggestedSuccess === 'boolean'}<small>
          Esito suggerito · {r.suggestedSuccess ? 'Successo' : 'Fallimento'}
        </small>{/if}
      {#if active === r.characterId && ((r.status === 'pending' && (isDm || !r.canConfirmAutomaticFailure)) || (isDm && r.status === 'answered'))}
        <div class="n-answer" data-pwa-update-blocked>
          <NumberKeypad
            label="Totale del tiro fisico, modificatori inclusi"
            min={-2147483648}
            max={2147483647}
            {value}
            onchange={changeValue}
          />
          <div class="n-actions">
            <button
              type="button"
              class="n-primary"
              disabled={busy || value === undefined}
              onclick={() => submit(isDm ? 'correct' : 'answer', r)}
            >
              {isDm ? 'Conferma correzione' : 'Invia totale'}
            </button>
            <button type="button" disabled={busy} onclick={clear}>Annulla inserimento</button>
          </div>
        </div>
      {:else}
        <div class="n-actions">
          {#if (!isDm && r.status === 'pending' && !r.canConfirmAutomaticFailure) || (isDm && (r.status === 'answered' || (r.status === 'pending' && (roll.reason === 'concentration' || r.canConfirmAutomaticFailure || r.effectSave))))}<button
              type="button"
              onclick={() => edit(r)}
            >
              {isDm ? 'Correggi totale' : 'Inserisci totale'}
            </button>{/if}
          {#if isDm && r.canConfirmAutomaticFailure}<button
              type="button"
              class="n-primary"
              disabled={busy}
              onclick={() => submit('confirmFailure', r)}
            >
              Conferma fallimento automatico
            </button>{/if}
          {#if isDm && r.status === 'pending'}<button
              disabled={busy}
              type="button"
              onclick={() => submit('cancel', r)}
            >
              Annulla richiesta
            </button>{/if}
        </div>
      {/if}
    </div>
  {/each}
  {#if status}<p role="status">{status}</p>{/if}{#if error}<p class="campaign-problem" role="alert">{error}</p>{/if}
</article>
