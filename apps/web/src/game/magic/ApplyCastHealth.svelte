<script lang="ts">
  import { ApiError, errorMessage } from '../../ui/api';
  import { newCommandId } from '../command';
  import { uncertainHitPointResult } from '../hp-api';
  import { damageDraft, damageTypes, hpInteger, maxHitPoints, type CastResultLink, type DamageBasis, type DamageType, type PreparedOperation, type SpellSaveOutcome } from '../hp-model';
  import {
    applyCastHealth, castHealthOperation, readCastHealthOptions, type CastHealthOptions, type CastHealthTarget,
  } from './api';
  import { spellAbility } from './presentation';

  let {campaignId, castId, revision}: {campaignId: string; castId: string; revision: number} = $props();

  type Attempt = {
    campaign: string; target: CastHealthTarget; link: CastResultLink;
    prepared: PreparedOperation; commandId: string; amount: number;
  };

  let view = $state<CastHealthOptions | null>(null);
  let pickedResult = $state(-1);
  let pickedTarget = $state('');
  let edit = $state<{key: string; amount?: number} | null>(null);
  let typedEdit = $state<{key: string; amounts: Partial<Record<DamageType, number>>} | null>(null);
  let basis = $state<DamageBasis>('original');
  let saveChoice = $state<{key: string; outcome: SpellSaveOutcome} | null>(null);
  let pending = $state<Attempt | null>(null);
  let busy = $state(false);
  let refreshing = $state(false);
  let problem = $state('');
  let feedback = $state('');
  let reload = $state(0);

  const openResults = $derived((view?.results ?? []).filter(row => row.targets.some(recipient => !recipient.settled)));
  const result = $derived(openResults.find(row => row.resultIndex === pickedResult) ?? openResults[0]);
  const canApply = (recipient: CastHealthTarget) => !recipient.settled && !recipient.damageProtection && !recipient.antimagicProtected;
  const recipients = $derived(result?.targets.filter(canApply) ?? []);
  const protectedRecipients = $derived(result?.targets.filter(recipient => !recipient.settled
    && (recipient.damageProtection || recipient.antimagicProtected)) ?? []);
  const hasApplicableResult = $derived(openResults.some(row => row.targets.some(canApply)));
  const target = $derived(recipients.length === 1 ? recipients[0] : recipients.find(row => targetKey(row) === pickedTarget));
  const editKey = $derived(result && target ? `${view?.castRevision}/${result.resultIndex}/${result.reportedTotal}/${targetKey(target)}` : '');
  const amount = $derived(edit?.key === editKey ? edit.amount : result?.reportedTotal);
  const saveDamage = $derived(result?.saveDamage);
  const independentDamage = $derived(saveDamage?.success === 'unchanged');
  const manualSaveDamage = $derived(!!saveDamage && !!target?.manualDamage);
  const saveOutcome = $derived(saveDamage && !independentDamage && !manualSaveDamage && saveChoice?.key === editKey
    ? saveChoice.outcome : undefined);
  const damageBasis = $derived(manualSaveDamage ? 'final' : independentDamage ? 'original' : basis);
  const fixedDamage = $derived(!!saveOutcome || independentDamage && !manualSaveDamage);
  const parts = $derived.by(() => {
    const amounts = typedEdit?.key === editKey ? typedEdit.amounts : undefined;
    if (saveDamage?.success === 'unchanged') {
      const {type, failed: reported} = saveDamage;
      return [{type, reported, amount: manualSaveDamage ? amounts?.[type] ?? reported : reported}];
    }
    if (saveDamage && saveOutcome) {
      return [{type: saveDamage.type, reported: saveDamage.failed, amount: saveDamage[saveOutcome]}];
    }
    const sums = new Map<DamageType, number>();
    for (const part of result?.damageComponents ?? []) sums.set(part.type, (sums.get(part.type) ?? 0) + part.total);
    return [...sums].map(([type, reported]) => ({type, reported,
      amount: amounts?.[type] ?? reported}));
  });
  const validParts = $derived(parts.every(part => hpInteger(part.amount) && (damageBasis === 'final' || part.amount <= part.reported))
    && hpInteger(parts.reduce((sum, part) => sum + part.amount, 0)));
  const typedOperation = $derived(parts.length && validParts ? damageDraft(damageBasis, parts, false) : null);
  const completed = $derived((view?.results ?? []).flatMap(row => row.targets.flatMap(recipient =>
    recipient.settled ? [{row, recipient, ...recipient.settled}] : [])));

  function targetKey(recipient: CastHealthTarget) {
    return recipient.kind === 'character' ? `pg/${recipient.id}` : `${recipient.encounterId}/${recipient.id}`;
  }

  $effect(() => {
    const campaign = campaignId;
    const cast = castId;
    void revision; void reload;
    const ctl = new AbortController();
    refreshing = true;
    void readCastHealthOptions(campaign, cast, ctl.signal).then(result => {
      if (!ctl.signal.aborted) view = result;
    }).catch(cause => {
      if (ctl.signal.aborted) return;
      view = null;
      if (!(cause instanceof ApiError && [401, 403, 404].includes(cause.status))) {
        problem = errorMessage(cause, 'Impossibile leggere i risultati applicabili.');
      }
    }).finally(() => { if (!ctl.signal.aborted) refreshing = false; });
    return () => ctl.abort();
  });

  async function submit() {
    if (busy) return;
    let attempt = pending;
    if (!attempt) {
      if (!result || !target || !view || refreshing) return;
      const typed = typedOperation?.basis === 'original' ? {
        ...typedOperation, confirmAssisted: true, provenance: {attackSource: 'notAttack' as const, magical: true},
      } : typedOperation;
      const operation = parts.length ? typed : hpInteger(amount) ? castHealthOperation(result.kind, amount) : null;
      if (!operation) return;
      attempt = {
        campaign: campaignId, target, link: {castId, resultIndex: result.resultIndex, reportedTotal: result.reportedTotal,
          ...(parts.length ? {castRevision: view.castRevision} : {}), ...(saveOutcome ? {saveOutcome} : {})},
        prepared: {
          revision: target.revision, sessionId: view.sessionId, membershipEpoch: view.membershipEpoch,
          operation,
        },
        commandId: newCommandId(), amount: operation.kind === 'damage'
          ? operation.parts.reduce((sum, part) => sum + part.amount, 0) : operation.kind === 'heal' ? operation.amount : 0,
      };
    }
    const command = attempt;
    busy = true;
    problem = '';
    feedback = '';
    const send = () => applyCastHealth(command.campaign, command.prepared, command.target, command.link, command.commandId);
    try {
      try { await send(); } catch (cause) {
        if (!uncertainHitPointResult(cause)) throw cause;
        await send();
      }
      pending = null;
      const match = targetKey(command.target);
      if (view) view = {...view, results:view.results.map(row => row.resultIndex === command.link.resultIndex ? {
        ...row, targets: row.targets.map(recipient => targetKey(recipient) === match
          ? {...recipient, settled: {amount: command.amount, commandId: command.commandId, saveOutcome: command.link.saveOutcome}} : recipient),
      } : row)};
      edit = null;
      typedEdit = null;
      saveChoice = null;
      feedback = `Decisione registrata per ${command.target.name}.`;
      reload += 1;
    } catch (cause) {
      if (uncertainHitPointResult(cause)) {
        pending = command;
        problem = 'Conferma da verificare. Riprova lo stesso comando.';
      } else {
        pending = null;
        if (cause instanceof ApiError && cause.status === 409) {
          problem = 'Il risultato o i punti ferita sono cambiati. Controlla i valori aggiornati e conferma di nuovo.';
          reload += 1;
        } else {
          problem = errorMessage(cause, 'La decisione non è stata registrata.');
        }
      }
    } finally { busy = false; }
  }
</script>

{#if result || completed.length || pending}
  <details class="cast-health">
    <summary>
      <span>{hasApplicableResult || pending ? 'Applica danni e cure' : result ? 'Protezione dei destinatari' : 'Danni e cure registrati'}</span>
      {#if completed.length}<small>{completed.length} {completed.length === 1 ? 'decisione' : 'decisioni'}</small>{/if}
    </summary>
    {#if result && !pending}
      <form class="decision" onsubmit={event => {event.preventDefault(); void submit();}}>
        {#if openResults.length > 1}
          <label>Risultato fisico
            <select value={result.resultIndex} disabled={busy}
              onchange={event => {pickedResult = Number(event.currentTarget.value); pickedTarget = ''; edit = null; saveChoice = null;}}>
              {#each openResults as row (row.resultIndex)}
                <option value={row.resultIndex}>{row.resultIndex + 1} · {row.kind === 'damage' ? 'Danni' : 'Cura'} · {row.reportedTotal}</option>
              {/each}
            </select>
          </label>
        {/if}
        {#if protectedRecipients.length}
          <ul class="protected" aria-label="Protezione dei destinatari" aria-live="polite">
            {#each protectedRecipients as recipient (targetKey(recipient))}
              <li><strong>{recipient.name}</strong>
                <small>{recipient.antimagicProtected ? 'Protetto dall’antimagia al rilascio del lancio' : recipient.damageProtection === 'pending'
                  ? 'Danni sospesi in attesa della reazione'
                  : 'Danni impediti dalla reazione'}</small>
              </li>
            {/each}
          </ul>
        {/if}
        {#if recipients.length > 1}
          <label>Destinatario
            <select aria-label="Destinatario dei punti ferita" value={target ? targetKey(target) : ''} disabled={busy}
              onchange={event => {pickedTarget = event.currentTarget.value; edit = null; saveChoice = null;}}>
              <option value="">Scegli un destinatario</option>
              {#each recipients as row (targetKey(row))}<option value={targetKey(row)}>{row.name}</option>{/each}
            </select>
          </label>
        {:else if target}
          <p>Destinatario · <strong>{target.name}</strong></p>
        {/if}
        {#if recipients.length}
          {#if independentDamage}
            <p>Il tiro salvezza riguarda gli altri effetti. {manualSaveDamage ? 'Inserisci i danni finali decisi al tavolo.' : ''}</p>
          {:else if saveDamage && manualSaveDamage}
            <p>Tiro salvezza su {spellAbility(saveDamage.ability)} · {saveDamage.failed} se fallito, {saveDamage.succeeded} se riuscito, prima delle difese.</p>
          {:else if saveDamage}
            <label>Tiro salvezza su {spellAbility(saveDamage.ability)}
              <select value={saveOutcome ?? ''} disabled={busy || !target} onchange={event => {
                const outcome = event.currentTarget.value;
                if (outcome === 'failed' || outcome === 'succeeded') {
                  basis = 'original';
                  saveChoice = {key: editKey, outcome};
                } else {
                  saveChoice = null;
                }
              }}>
                <option value="">Importi decisi al tavolo</option>
                <option value="failed">Fallito · {saveDamage.failed} prima delle difese</option>
                <option value="succeeded">Riuscito · {saveDamage.succeeded} prima delle difese</option>
              </select>
            </label>
          {/if}
          {#if parts.length}
            <label>Danni registrati
              <select value={damageBasis} disabled={busy || !target || fixedDamage || manualSaveDamage}
                onchange={event => {basis = event.currentTarget.value === 'final' ? 'final' : 'original';}}>
                <option value="original">Prima delle difese</option>
                <option value="final">Danni finali al tavolo</option>
              </select>
            </label>
            <div class="amounts">
              {#each parts as part (part.type)}
                <div class="reported"><span>{damageTypes[part.type]} · comunicato</span><strong>{part.reported}</strong></div>
                <label>{damageTypes[part.type]} da applicare
                  <input type="number" value={Number.isFinite(part.amount) ? part.amount : ''} min="0"
                    max={damageBasis === 'original' ? part.reported : maxHitPoints}
                    step="1" inputmode="numeric" required disabled={busy || !target || fixedDamage}
                    oninput={event => typedEdit = {key: editKey, amounts: {
                      ...(typedEdit?.key === editKey ? typedEdit.amounts : {}), [part.type]: event.currentTarget.valueAsNumber,
                    }}} />
                </label>
              {/each}
            </div>
            <button type="submit" class="shell-button shell-primary" disabled={busy || refreshing || !target || !typedOperation}>
              Conferma danni per tipo
            </button>
          {:else}
          <div class="amounts">
            <div class="reported"><span>{result.kind === 'damage' ? 'Danni comunicati' : 'Cura comunicata'}</span><strong>{result.reportedTotal}</strong></div>
            <label>{result.kind === 'damage' ? 'Danni finali' : 'Cura decisa'}
              <input type="number" value={amount ?? ''} min="0" max={maxHitPoints} step="1" inputmode="numeric" required disabled={busy || !target}
                oninput={event => edit = {key: editKey, amount: event.currentTarget.valueAsNumber}} />
            </label>
          </div>
          {#if result.kind === 'damage'}<p>Inserisci il totale dopo difese e reazioni risolte al tavolo.</p>{/if}
          <button type="submit" class="shell-button shell-primary" disabled={busy || refreshing || !target || !hpInteger(amount)}>
            {result.kind === 'damage' ? 'Conferma danni finali' : 'Conferma cura'}
          </button>
          {/if}
        {/if}
      </form>
    {:else if pending}
      <div class="decision">
        <p>Quantità da confermare · <strong>{pending.amount} PF</strong> per {pending.target.name}</p>
        <button class="shell-button shell-primary" type="button" disabled={busy} onclick={submit}>Riprova conferma</button>
      </div>
    {/if}
    {#if completed.length}
      <ul class="receipts" aria-label="Decisioni registrate">
        {#each completed as receipt (`${receipt.row.resultIndex}/${targetKey(receipt.recipient)}`)}
          <li><span>{receipt.recipient.name}<small class="effective">Comunicato · {receipt.row.reportedTotal}</small></span>
            <span>{receipt.saveOutcome === 'succeeded' ? 'Tiro salvezza riuscito' : receipt.saveOutcome === 'failed' ? 'Tiro salvezza fallito' : receipt.row.kind === 'damage' ? 'Danni finali' : 'Cura decisa'} · <strong>{receipt.amount} PF</strong>
              {#if receipt.effectiveAmount != null && receipt.effectiveAmount !== receipt.amount}
                <small class="effective">{receipt.effectiveAmount} PF {receipt.row.kind === 'damage' ? 'sottratti' : 'recuperati'}</small>
              {/if}
            </span></li>
        {/each}
      </ul>
    {/if}
  </details>
{/if}
{#if feedback}<p class="campaign-feedback" role="status">{feedback}</p>{/if}
{#if problem}<p class="campaign-problem" role="alert">{problem}</p>{/if}

<style>
  .cast-health{margin:.65rem 0 0;padding:0 .75rem;border:1px solid var(--border);border-radius:var(--radius-control)}
  summary{box-sizing:border-box;min-height:var(--control-min);padding-block:.65rem;cursor:pointer;font:1.04rem/1.3 var(--heading)}
  summary small{margin-inline-start:.4rem;color:var(--muted);font:500 var(--label-size)/1.3 var(--sans)}
  .decision{display:grid;gap:.55rem;margin:.13rem 0 .75rem;max-width:36rem}
  .amounts{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));align-items:end;gap:.7rem}
  label,.reported{display:grid;min-width:0;gap:.25rem;font-size:var(--label-size)}
  .reported{color:var(--muted);padding-block:.15rem}
  .reported strong{font-size:1.15rem;color:var(--ink);font-variant-numeric:tabular-nums}
  input,select{width:100%;min-width:0;font-variant-numeric:tabular-nums}
  p{margin:0;color:var(--muted)}
  button{justify-self:start}
  .protected{display:grid;gap:.35rem;list-style:none;padding:0;margin:0}
  .protected li{padding:.32rem .62rem;border-inline-start:2px solid var(--accent);font-size:var(--label-size)}
  .protected small{display:block;color:var(--muted)}
  .receipts{display:grid;gap:.35rem;list-style:none;padding:.55rem 0 .7rem;margin:0;border-top:1px solid var(--border)}
  .receipts li{display:flex;flex-wrap:wrap;justify-content:space-between;gap:.2rem .5rem;font-size:var(--label-size)}
  .effective{display:block;color:var(--muted);font:inherit}
  .campaign-feedback,.campaign-problem{margin:.45rem 0 0}
</style>
