<script lang="ts">
  import { onMount, tick, untrack, type Snippet } from 'svelte';
  import { latestRequest } from '../../campaigns/view';
  import { hitPointError } from '../hp-api';
  import { attackSourceKeys, attackSources, damageDraft, damageTypeKeys, damageTypes, defenseKinds, hpInteger, maxHitPoints, prepareHitPointOperation, previewMatches, targetLightKeys, targetLightLabels } from '../hp-model';
  import type { AttackSource, DamageContextFields, DamageDraftPart, DamageType, HitPointOperation, HitPointPreview, HitPointView, PreparedOperation, TargetLight } from '../hp-model';
  import NumberKeypad from './NumberKeypad.svelte';
  import Icon, { type IconName } from '../../ui/Icon.svelte';
  import { errorMessage } from '../../ui/api';
  import { newCommandId } from '../command';
  import { uncertainHitPointResult } from '../hp-api';
  import { listDamageReactions, offerDamageReaction, type ReactionOption, type ReactionTarget } from '../damage-reactions';

  type Operation = 'damage' | 'heal' | 'temporary';
  type DamagePart = DamageDraftPart & { id: number };

  let { snapshot, busy, checking, problem, onclose, onadmin, preview, submit, initial = 'damage', subject, recovery, reactionTarget, onReactionChanged, damageContext }: {
    snapshot: HitPointView;
    initial?: Operation;
    subject?: string;
    recovery?: Snippet;
    reactionTarget?: ReactionTarget;
    damageContext?: DamageContextFields;
    onReactionChanged?: () => void;
    busy: boolean;
    checking: boolean;
    problem: string;
    onclose: () => void;
    onadmin?: () => void;
    preview: (operation: PreparedOperation, signal: AbortSignal) => Promise<HitPointPreview>;
    submit: (operation: PreparedOperation) => Promise<void>;
  } = $props();

  const uid = $props.id();
  const tabs: { value: Operation; label: string; icon: IconName; permission: keyof HitPointView['capabilities'] }[] = [
    { value: 'damage', label: 'Danno', icon: 'damage-generic', permission: 'applyDamage' },
    { value: 'heal', label: 'Cura', icon: 'heart', permission: 'applyHealing' },
    { value: 'temporary', label: 'PF Temporanei', icon: 'proficiency', permission: 'grantTemporary' },
  ];
  const verbs = { damage: 'Applica danno', heal: 'Applica cura', temporary: 'Concedi PF temporanei' };
  const previews = latestRequest();

  let dialog: HTMLDialogElement;
  let selection = $state<Operation>(untrack(() => initial));
  let healAmount = $state<number>();
  let temporaryAmount = $state<number>();
  let parts = $state<DamagePart[]>([{ id: 0, type: 'generic' }]);
  let activeId = $state(0);
  let nextId = 1;
  let finalDamage = $state<boolean>();
  let override = $state(false);
  let overrides = $state<Partial<Record<DamageType, number>>>({});
  let critical = $state(false);
  let replace = $state<boolean>();
  let preparing = $state(false);
  let previewProblem = $state('');
  let accepted = $state.raw<{ input: PreparedOperation; reply: HitPointPreview }>();
  let partList = $state<HTMLDivElement>();
  let reactionOptions = $state.raw<ReactionOption[]>([]);
  let reactionChoice = $state('');
  let attackHit = $state(false);
  let attackerVisible = $state(false);
  let rangedWeapon = $state(false);
  let attackSource = $state<AttackSource>();
  let magical = $state<boolean>();
  let silvered = $state<boolean>();
  let adamantine = $state<boolean>();
  let targetLight = $state<TargetLight>();
  const showMagical = $derived(attackSource !== 'spellAttack'
    && (damageContext?.sourceMagic || !!attackSource && attackSource !== 'notAttack'));
  const materialApplies = $derived(attackSource !== 'notAttack' && attackSource !== 'spellAttack');
  const showSilvered = $derived(materialApplies && damageContext?.silvered);
  const showAdamantine = $derived(materialApplies && damageContext?.adamantine);
  let heldShield = $state<boolean>();
  const rangedWeaponShield = $derived(snapshot.rangedWeaponShields?.[0]);
  let reactionBusy = $state(false);
  let reactionProblem = $state('');

  const visibleTabs = $derived(tabs.filter(tab => snapshot.capabilities[tab.permission]));
  const operation = $derived(visibleTabs.some(tab => tab.value === selection) ? selection : visibleTabs[0]?.value);
  const { current, maximum, temporary } = $derived(snapshot.hitPoints);
  const activePart = $derived(parts.find(part => part.id === activeId));
  const incompleteCount = $derived(parts.filter(part => !hpInteger(part.amount)).length);
  const basis = $derived((finalDamage ?? (snapshot.mode === 'manual' && !override)) ? 'final' : 'original');
  const canRecordCritical = $derived(current === 0 || snapshot.capabilities.overrideDamage);

  // Defense and rounding apply once to the subtotal for each type.
  const groups = $derived.by(() => {
    const totals = new Map<DamageType, number[]>();
    for (const { type, amount } of parts) {
      if (!hpInteger(amount)) continue;
      const amounts = totals.get(type);
      if (amounts) amounts.push(amount);
      else totals.set(type, [amount]);
    }
    return Array.from(totals, ([type, amounts]) => ({
      type, amounts, amount: amounts.reduce((sum, amount) => sum + amount, 0), finalAmount: overrides[type],
    }));
  });

  const requested = $derived.by((): HitPointOperation | null => {
    if (operation === 'damage') {
      const draft = damageDraft(basis, groups, basis === 'original' && override && snapshot.capabilities.overrideDamage);
      if (!draft) return null;
      if (draft.basis === 'original' && !draft.overrideFinal && snapshot.capabilities.overrideDamage) {
        const provenance = {
          attackSource,
          magical: showMagical ? magical : undefined,
          silvered: showSilvered ? silvered : undefined,
          adamantine: showAdamantine ? adamantine : undefined,
          targetLight: damageContext?.targetLight ? targetLight : undefined,
          heldShield: attackSource === 'rangedWeapon' && rangedWeaponShield && heldShield !== undefined
            ? {itemId: rangedWeaponShield.itemId, itemRevision: rangedWeaponShield.itemRevision, held: heldShield}
            : undefined,
        };
        if (Object.values(provenance).some(value => value !== undefined)) draft.provenance = provenance;
      }
      return {...draft, ...(canRecordCritical && critical ? { critical } : {})};
    }
    if (operation === 'heal' && hpInteger(healAmount, 1)) return { kind: 'heal', amount: healAmount };
    if (operation === 'temporary' && hpInteger(temporaryAmount, 1) && (temporary === 0 || replace !== undefined)) {
      return { kind: 'grantTemporary', amount: temporaryAmount, replace: replace === true };
    }
    return null;
  });

  const result = $derived(accepted && previewMatches(accepted.input, snapshot, requested) ? accepted.reply : null);
  const ready = $derived(!!result?.resolution && !busy && !checking && (operation !== 'damage' || incompleteCount === 0));

  const selectedReaction = $derived(reactionOptions.find(option => option.source.entryId === reactionChoice));
  const eligibleReaction = $derived(selectedReaction && attackHit && (
    selectedReaction.trigger === 'hit' || (selectedReaction.trigger === 'visibleHit' && attackerVisible)
      || (selectedReaction.trigger === 'rangedWeaponHit' && rangedWeapon)
  ) && (!selectedReaction.damageTypes.length || groups.some(part =>
    part.amount > 0 && selectedReaction.damageTypes.includes(part.type))));

  $effect(() => {
    const target = reactionTarget;
    void snapshot.revision;
    if (!target || !snapshot.capabilities.overrideDamage || !snapshot.sessionId) return;
    const request = new AbortController();
    void listDamageReactions(target, request.signal).then(result => {
      if (!request.signal.aborted) reactionOptions = result.pending ? [] : result.options;
    }).catch(() => { if (!request.signal.aborted) reactionOptions = []; });
    return () => request.abort();
  });

  onMount(() => {
    const opener = document.activeElement;
    dialog.showModal();
    focusTab();
    return () => { void tick().then(() => {
      if (opener instanceof HTMLElement && opener.isConnected) opener.focus({ preventScroll: true });
    }); };
  });

  $effect(() => {
    const requestedOperation = requested;
    const input = !checking && requestedOperation ? prepareHitPointOperation(snapshot, requestedOperation) : null;
    previewProblem = '';
    if (!input) {
      preparing = false;
      return;
    }
    preparing = true;
    const request = previews.begin();
    const timer = window.setTimeout(async () => {
      try {
        const reply = await preview(input, request.signal);
        if (request.current() && reply.revision === input.revision) accepted = { input, reply };
      } catch (error) {
        if (request.current()) previewProblem = hitPointError(error, 'Impossibile calcolare il risultato.');
      } finally {
        if (request.current()) preparing = false;
      }
    }, 140);
    return () => { window.clearTimeout(timer); previews.cancel(); };
  });

  function focusTab() {
    dialog.querySelector<HTMLButtonElement>('[role="tab"][aria-selected="true"]')?.focus({ preventScroll: true });
  }

  function selectOperation(next: Operation) {
    selection = next;
    dialog.querySelector('.dialog-body')?.scrollTo(0, 0);
  }

  async function tabKey(event: KeyboardEvent, index: number) {
    const length = visibleTabs.length;
    const next = {
      ArrowLeft: visibleTabs[(index + length - 1) % length]?.value,
      ArrowRight: visibleTabs[(index + 1) % length]?.value,
      Home: visibleTabs[0]?.value,
      End: visibleTabs[length - 1]?.value,
    }[event.key];
    if (!next) return;
    event.preventDefault();
    selectOperation(next);
    await tick();
    focusTab();
  }

  function setAmount(value: number | undefined) {
    if (operation === 'damage' && activePart) activePart.amount = value;
    if (operation === 'heal') healAmount = value;
    if (operation === 'temporary') temporaryAmount = value;
  }

  async function addPart() {
    if (incompleteCount) return;
    const id = nextId++;
    parts.push({ id, type: 'generic' });
    activeId = id;
    await tick();
    if (partList) partList.scrollLeft = partList.scrollWidth;
  }

  async function removePart(id: number) {
    const index = parts.findIndex(part => part.id === id);
    parts.splice(index, 1);
    if (activeId === id) activeId = parts[Math.min(index, parts.length - 1)]?.id ?? -1;
    await tick();
    dialog.querySelector<HTMLButtonElement>(`[data-part="${activeId}"]`)?.focus();
  }

  async function requestReaction() {
    if (!reactionTarget || !selectedReaction || !eligibleReaction || !ready || reactionBusy
      || requested?.kind !== 'damage' || requested.basis !== 'original' || requested.overrideFinal) return;
    const command = result?.requiresConfirmation ? {...requested, confirmAssisted: true} : requested;
    const input = prepareHitPointOperation(snapshot, command);
    const context = {attackHit, attackerVisible, rangedWeapon};
    const commandId = newCommandId();
    const target = reactionTarget;
    const option = selectedReaction;
    reactionBusy = true;
    reactionProblem = '';
    const send = () => offerDamageReaction(target, input, option, context, commandId);
    try {
      try { await send(); } catch (error) {
        if (!uncertainHitPointResult(error)) throw error;
        await send();
      }
      onReactionChanged?.();
      dialog.close();
    } catch (error) {
      reactionProblem = errorMessage(error, 'Impossibile proporre la reazione.');
    } finally {
      reactionBusy = false;
    }
  }

  function apply(event: SubmitEvent) {
    event.preventDefault();
    if (!ready || !result || !requested || reactionBusy) return;
    const command = requested.kind === 'damage' && result.requiresConfirmation
      ? { ...requested, confirmAssisted: true }
      : requested;
    void submit(prepareHitPointOperation(snapshot, command));
  }
</script>

{#snippet attestationOptions()}
  <option value="">Non verificato al tavolo</option>
  <option value="true">Sì</option>
  <option value="false">No</option>
{/snippet}

<dialog class="health-dialog" bind:this={dialog} aria-label={subject ? "Punti ferita · " + subject : "Punti ferita"} aria-busy={checking || busy} onclose={onclose} data-pwa-update-blocked
  oncancel={(event) => { if (busy || reactionBusy) event.preventDefault(); }}>
  <form onsubmit={apply}>
    {#if subject}<p class="subject">{subject}</p>{/if}
    {#if recovery}{@render recovery()}{/if}
    <header class="dialog-bar">
      <div class="operation-tabs" role="tablist" aria-label="Operazioni sui punti ferita">
        {#each visibleTabs as tab, index (tab.value)}
          <button type="button" role="tab" id={uid + '-tab-' + tab.value}
            aria-selected={operation === tab.value} aria-controls={uid + '-panel-' + tab.value}
            tabindex={operation === tab.value ? 0 : -1} disabled={busy}
            onclick={() => selectOperation(tab.value)} onkeydown={(event) => tabKey(event, index)}><Icon name={tab.icon} size={24}/>{tab.label}</button>
        {/each}
      </div>
      <button type="button" disabled={busy} class="shell-button shell-plain close" aria-label="Chiudi punti ferita"
        onclick={() => dialog.close()}><Icon name="x" size={24} /></button>
    </header>

    <div class="dialog-body">
      {#each visibleTabs as tab (tab.value)}
        <div class="operation-panel" class:centered={tab.value !== 'damage'} role="tabpanel" id={uid + '-panel-' + tab.value}
          aria-labelledby={uid + '-tab-' + tab.value} inert={operation !== tab.value} aria-hidden={operation !== tab.value}>
          <fieldset disabled={busy} class="editor" class:damage-editor={tab.value === 'damage'}>
            {#if tab.value === 'damage'}
              {#if activePart}
                <NumberKeypad label="Quantità" showLabel={false} value={activePart.amount} max={maxHitPoints} onchange={setAmount} />

                <fieldset class="types">
                  <legend>Tipo di danno</legend>
                  <div class="type-grid">
                    {#each damageTypeKeys as type (type)}
                      <label>
                        <input type="radio" name={uid + '-type'} value={type} checked={activePart.type === type}
                          onchange={() => { if (activePart) activePart.type = type; }} />
                        <Icon name={`damage-${type}`} size={30} />
                        <span>{damageTypes[type]}</span>
                      </label>
                    {/each}
                  </div>
                </fieldset>
              {/if}

              <div class="parts-section">
                <div class="part-list" bind:this={partList} role="group" aria-label="Componenti del danno">
                  {#each parts as part, index (part.id)}
                    <div class="part" class:active={activeId === part.id}>
                      <button type="button" class="part-select" data-part={part.id} aria-pressed={activeId === part.id}
                        onclick={() => activeId = part.id}>
                        <Icon name={`damage-${part.type}`} size={22} />
                        {damageTypes[part.type]} <strong>{part.amount ?? '—'}</strong>
                      </button>
                      {#if parts.length > 1}
                        <button type="button" class="part-remove" aria-label={`Rimuovi componente ${index + 1}, ${damageTypes[part.type]}`}
                          onclick={() => removePart(part.id)}><Icon name="x" size={22} /></button>
                      {/if}
                    </div>
                  {/each}
                </div>
                <button type="button" class="shell-button shell-plain add" aria-label="Aggiungi componente" title="Aggiungi componente"
                  disabled={incompleteCount > 0} onclick={addPart}><Icon name="plus" size={22} /><span>Aggiungi</span></button>
              </div>
            {:else}
              <NumberKeypad label="Quantità" showLabel={false} value={tab.value === 'heal' ? healAmount : temporaryAmount} max={maxHitPoints} onchange={setAmount} />
            {/if}
            {#if tab.value === 'damage'}
              <div class="damage-options">
                {#if basis === 'original' && !override && snapshot.capabilities.overrideDamage}
                  <label class="choice">Fonte del danno
                    <select value={attackSource ?? ''} onchange={event => {
                      attackSource = (event.currentTarget.value || undefined) as AttackSource | undefined;
                      heldShield = undefined;
                      magical = undefined;
                      silvered = undefined;
                      adamantine = undefined;
                      rangedWeapon = attackSource === 'rangedWeapon';
                    }}>
                      <option value="">Non verificata al tavolo</option>
                      {#each attackSourceKeys as source (source)}<option value={source}>{attackSources[source]}</option>{/each}
                    </select>
                  </label>
                  {#if showMagical}
                    <label class="choice">Danno magico
                      <select value={magical === undefined ? '' : String(magical)} onchange={event => {
                        const value = event.currentTarget.value;
                        magical = value ? value === 'true' : undefined;
                      }}>
                        {@render attestationOptions()}
                      </select>
                    </label>
                  {/if}
                  {#if showSilvered}
                    <label class="choice">Fonte argentata
                      <select value={silvered === undefined ? '' : String(silvered)} onchange={event => {
                        const value = event.currentTarget.value;
                        silvered = value ? value === 'true' : undefined;
                      }}>
                        {@render attestationOptions()}
                      </select>
                    </label>
                  {/if}
                  {#if showAdamantine}
                    <label class="choice">Fonte di adamantio
                      <select value={adamantine === undefined ? '' : String(adamantine)} onchange={event => {
                        const value = event.currentTarget.value;
                        adamantine = value ? value === 'true' : undefined;
                      }}>
                        {@render attestationOptions()}
                      </select>
                    </label>
                  {/if}
                  {#if damageContext?.targetLight}
                    <label class="choice">Luce sul bersaglio
                      <select value={targetLight ?? ''} onchange={event => {
                        targetLight = (event.currentTarget.value || undefined) as TargetLight | undefined;
                      }}>
                        <option value="">Non verificata al tavolo</option>
                        {#each targetLightKeys as light (light)}
                          <option value={light}>{targetLightLabels[light]}</option>
                        {/each}
                      </select>
                    </label>
                  {/if}
                  {#if attackSource === 'rangedWeapon' && rangedWeaponShield}
                    <label class="choice">{rangedWeaponShield.name} impugnato
                      <select value={heldShield === undefined ? '' : String(heldShield)} onchange={event => {
                        const value = event.currentTarget.value;
                        heldShield = value ? value === 'true' : undefined;
                      }}>
                        <option value="">Non verificato al tavolo</option>
                        <option value="true">Sì</option>
                        <option value="false">No</option>
                      </select>
                    </label>
                  {/if}
                {/if}
                {#if canRecordCritical}<label class="choice"><input type="checkbox" bind:checked={critical} /> Colpo critico già incluso nel totale</label>{/if}
                {#if reactionOptions.length && basis === 'original' && !override}
                  <details>
                    <summary>Reazione prima del danno</summary>
                    <label class="choice"><input type="checkbox" bind:checked={attackHit} /> Attacco a segno</label>
                    <label class="choice"><input type="checkbox" bind:checked={attackerVisible} /> Attaccante visibile</label>
                    {#if !attackSource}<label class="choice"><input type="checkbox" bind:checked={rangedWeapon} /> Attacco con arma a distanza</label>{/if}
                    <label class="choice">Capacità
                      <select bind:value={reactionChoice}>
                        <option value="">Scegli una capacità</option>
                        {#each reactionOptions as option (option.source.entryId)}
                          <option value={option.source.entryId}>{option.title}</option>
                        {/each}
                      </select>
                    </label>
                    {#if groups.length > 1}<p class="hint">La riduzione segue l’ordine dei tipi di danno qui sopra.</p>{/if}
                    <button type="button" class="shell-button" disabled={!ready || !eligibleReaction || reactionBusy}
                      onclick={requestReaction}>Proponi reazione</button>
                    {#if reactionProblem}<p class="problem" role="alert">{reactionProblem}</p>{/if}
                  </details>
                {/if}
                <details>
                  <summary>Danno deciso al tavolo</summary>
                  <label class="choice"><input type="checkbox" checked={basis === 'final'}
                    onchange={event => { finalDamage = event.currentTarget.checked; if (finalDamage) override = false; }} /> Inserisci il danno finale</label>
                  {#if snapshot.capabilities.overrideDamage}
                    <label class="choice"><input type="checkbox" bind:checked={override}
                      onchange={() => { if (override) finalDamage = false; }} /> Conserva gli importi originali e imposta i subtotali finali</label>
                    {#if override}
                      <div class="damage-overrides">
                        {#each groups as part (part.type)}
                          <label>{damageTypes[part.type]} <input aria-label={damageTypes[part.type] + ', danno finale'} type="number" min="0"
                            max={maxHitPoints} inputmode="numeric" bind:value={overrides[part.type]} /></label>
                        {/each}
                      </div>
                    {/if}
                  {/if}
                </details>
              </div>
            {/if}
          </fieldset>

          <section class="preview" aria-label="Resoconto punti ferita">
            <div class="snapshot" aria-label={`${current} punti ferita su ${maximum}, ${temporary} temporanei`}>
              <strong>{current}</strong><span> / {maximum}</span>{#if temporary > 0}<b>+{temporary}</b>{/if}
            </div>
            {#if tab.value === 'temporary' && temporary > 0 && hpInteger(temporaryAmount, 1)}
              <fieldset disabled={busy} class="temporary-choice">
                <legend>PF temporanei già presenti</legend>
                <label class="choice"><input type="radio" name={uid + '-temporary'} bind:group={replace} value={false} /> Conserva {temporary}</label>
                <label class="choice"><input type="radio" name={uid + '-temporary'} bind:group={replace} value={true} /> Sostituisci con {temporaryAmount}</label>
              </fieldset>
            {/if}
            {#if operation === tab.value}
              <div aria-live="polite" aria-atomic="true">
                {#if previewProblem}
                  <p class="problem" role="alert">{previewProblem}</p>
                {:else if result?.resolution}
                  {@const resolved = result.resolution}
                  {#if result.phase}<p class="shell-hint">{result.phase.name} ripristina {result.phase.restoredHp} PF.</p>{/if}
                  {@const life = result.life}
                  {#if tab.value === 'damage'}
                    <dl class="breakdown">
                      {#each resolved.parts as part (part.damageType)}
                        {@const type = part.damageType ?? 'generic'}
                        {@const amounts = groups.find(group => group.type === type)?.amounts ?? []}
                        <div>
                          <dt>{damageTypes[type]}
                            {#if amounts.length > 1}<small>{amounts.join(' + ')}</small>{/if}
                            {#each part.appliedDefenses as defense}
                              <small>{defenseKinds[defense]}</small>
                            {/each}
                          </dt>
                          <dd>{#if part.originalAmount !== null && part.originalAmount !== part.finalAmount}<span class="previous">{part.originalAmount} → </span>{/if}{part.finalAmount}</dd>
                        </div>
                      {/each}
                      {#if resolved.absorbedTemporary > 0}
                        <div><dt>Assorbiti dai PF temporanei</dt><dd>−{resolved.absorbedTemporary}</dd></div>
                      {/if}
                      <div class="total"><dt>{incompleteCount ? 'Danno netto parziale' : 'Danno netto'}</dt><dd>{resolved.totalDamage - resolved.absorbedTemporary}</dd></div>
                      {#if resolved.excessDamage > 0}<div><dt>Danno eccedente</dt><dd>{resolved.excessDamage}</dd></div>{/if}
                    </dl>
                    {#if incompleteCount}
                      <p class="hint">{incompleteCount === 1 ? '1 componente da completare' : incompleteCount + ' componenti da completare'}</p>
                    {/if}
                  {:else if tab.value === 'heal'}
                    <p class="explanation">{resolved.healingPrevented
                      ? 'Un effetto impedisce il recupero dei PF.'
                      : `${resolved.after.current - resolved.before.current} PF recuperati.`}</p>
                  {/if}
                  {#if life?.state === 'pending' && snapshot.life?.state !== 'pending'}
                    <p class="problem">{life.failures === 3 ? 'Tre fallimenti contro morte.' : 'Danno massiccio.'}
                      Morte in attesa di conferma del Dungeon Master.</p>
                  {:else if life && life.failures !== snapshot.life?.failures}
                    <p class="problem">Fallimenti contro morte: {life.failures} / 3.</p>
                  {/if}
                  <div class="forecast">
                    {#if tab.value === 'temporary'}
                      <span>PF temporanei</span>
                      <span><span class="previous">{resolved.before.temporary} → </span><strong>{resolved.after.temporary}</strong></span>
                    {:else}
                      <span>PF</span>
                      <span><span class="previous">{resolved.before.current} → </span><strong>{resolved.after.current}</strong></span>
                    {/if}
                  </div>
                {:else if preparing}
                  <p class="hint">Calcolo in corso…</p>
                {:else if tab.value === 'temporary' && hpInteger(temporaryAmount, 1) && temporary > 0}
                  <p class="hint">Scegli quali PF temporanei mantenere.</p>
                {:else}
                  <p class="hint">Inserisci una quantità per vedere il risultato.</p>
                {/if}
              </div>
            {/if}
          </section>
        </div>
      {/each}
    </div>

    <footer>
      {#if problem}<p class="problem" role="alert">{problem}</p>{/if}
      {#if onadmin}<button type="button" class="shell-button shell-plain" disabled={busy} onclick={onadmin}>Correzioni</button>{/if}
      <div class="footer-actions">
        <button type="button" class="shell-button shell-plain" disabled={busy} onclick={() => dialog.close()}>Annulla</button>
        <button type="submit" class="shell-button shell-primary" disabled={!ready || reactionBusy}>
          {#each visibleTabs as tab}
            <span class="action-label" class:inactive={tab.value !== operation} aria-hidden={tab.value !== operation}>{tab.value === 'temporary' && temporary > 0 && replace === false ? 'Conserva i PF attuali' : verbs[tab.value]}</span>
          {/each}
        </button>
      </div>
    </footer>
  </form>
</dialog>

<style>
  .subject { margin: 0; padding: 1rem 1rem 0; font: 1.3rem/1.2 var(--heading); }
  .health-dialog {
    --safe-top: max(var(--space-2), env(safe-area-inset-top, 0px));
    --safe-right: max(var(--space-2), env(safe-area-inset-right, 0px));
    --safe-bottom: max(var(--space-2), env(safe-area-inset-bottom, 0px));
    --safe-left: max(var(--space-2), env(safe-area-inset-left, 0px));
    --dialog-gutter: clamp(1rem, 2.5vw, 2rem);
    --control-size: clamp(1.0625rem, 1rem + .35vw, 1.25rem);
    --label-size: 1rem;
    --caption-size: 1rem;
    --control-min: 3.25rem;
    --stat-size: clamp(2rem, 3vw, 2.5rem);
    --subsection-size: 1.5rem;
    box-sizing: border-box;
    inset: var(--safe-top) var(--safe-right) var(--safe-bottom) var(--safe-left);
    inline-size: min(68rem, calc(100% - var(--safe-left) - var(--safe-right)));
    max-inline-size: none;
    max-block-size: calc(100dvh - var(--safe-top) - var(--safe-bottom));
    margin: auto;
    padding: 0;
    overflow: hidden;
    border: 0;
    border-radius: var(--radius-panel);
    background: var(--surface);
    color: var(--ink);
    box-shadow: var(--shadow);
    font: var(--control-size) / var(--control-line-height) var(--sans);
    font-variant-numeric: var(--numeric);
  }

  .health-dialog::backdrop { background: var(--backdrop); }
  form {
    display: flex;
    flex-direction: column;
    max-block-size: calc(100dvh - var(--safe-top) - var(--safe-bottom) - 2px);
    margin: 0;
  }
  .dialog-bar { display: flex; flex: none; align-items: center; justify-content: space-between; gap: var(--space-1); padding-inline: var(--dialog-gutter); border-block-end: 1px solid var(--border); }
  .health-dialog .shell-button { font-size: var(--control-size); min-block-size: var(--control-min); }
  .close { flex: none; inline-size: var(--control-min); padding: 0; }
  .operation-tabs { display: flex; min-width: 0; gap: var(--space-2); }
  .operation-tabs button {
    display: inline-flex; align-items: center; justify-content: center; gap: var(--space-1);
    min-block-size: var(--control-min);
    margin-block-end: -1px;
    padding: var(--space-1) var(--space-2);
    border: 0;
    border-block-end: 2px solid transparent;
    border-radius: var(--radius-control) var(--radius-control) 0 0;
    background: transparent;
    font: inherit;
    font-weight: var(--weight-semibold);
    color: var(--muted);
    cursor: pointer;
  }
  .operation-tabs button[aria-selected="true"] { border-color: var(--accent); color: var(--ink); }

  .dialog-body {
    display: grid;
    padding: var(--space-5) var(--dialog-gutter);
    min-block-size: 0;
    overflow: auto;
    overscroll-behavior: contain;
  }
  /* Every panel contributes its intrinsic height to the same grid cell. */
  .operation-panel {
    grid-area: 1 / 1;
    display: grid;
    grid-template-columns: minmax(0, 2.2fr) minmax(0, 1fr);
    gap: var(--space-3) var(--space-5);
    align-content: start;
    align-items: start;
  }
  .operation-panel.centered { align-content: center; }
  .centered .editor { justify-self: center; width: min(100%, 16rem); }
  .operation-panel[inert] { visibility: hidden; }
  .editor { min-inline-size: 0; }
  fieldset { margin: 0; padding: 0; border: 0; min-inline-size: 0; }
  legend { padding: 0; margin-block-end: var(--space-2); font-weight: var(--weight-semibold); }
  .type-grid label {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: center;
    box-sizing: border-box;
    min-block-size: var(--control-min);
    padding: var(--space-1) var(--space-2);
    border: 0;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--muted);
    cursor: pointer;
  }
  .type-grid label:hover { color: var(--ink); }
  .type-grid input {
    position: absolute;
    inset: 0;
    inline-size: 100%;
    block-size: 100%;
    margin: 0;
    opacity: 0;
    cursor: inherit;
  }
  .type-grid label:has(input:checked) {
    color: var(--accent);
    font-weight: var(--weight-semibold);
    text-decoration: underline;
    text-underline-offset: .3em;
  }
  .type-grid label:has(input:focus-visible) {
    outline: var(--focus-width) solid var(--focus);
    outline-offset: var(--focus-offset);
  }
  .hint { margin: var(--space-2) 0 0; color: var(--muted); font-size: var(--caption-size); }

  .damage-editor { display: grid; grid-template-columns: minmax(0, 16rem) minmax(0, 1fr); align-items: start; gap: var(--space-4); }
  .damage-editor .parts-section { grid-column: 1 / -1; }
  .type-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 6.5rem), 1fr)); gap: var(--space-2) var(--space-1); }
  .type-grid label { flex-direction: column; gap: var(--space-1); padding: var(--space-1); font-size: var(--label-size); }
  .type-grid label span { max-inline-size: 100%; overflow-wrap: anywhere; text-align: center; }

  .parts-section { display: grid; grid-template-columns: minmax(0, 1fr) auto; align-items: start; gap: var(--space-2); margin-block-start: var(--space-2); }
  .part-list { display: flex; align-items: center; gap: var(--space-2); overflow-x: scroll; overscroll-behavior-x: contain; scrollbar-width: thin; padding: 3px; }
  .part { display: inline-flex; flex: none; white-space: nowrap; }
  .part.active .part-select { text-decoration: underline; text-underline-offset: .3em; }
  .part button {
    display: inline-flex;
    align-items: center;
    min-block-size: var(--control-min);
    gap: var(--space-1);
    border: 0;
    color: var(--ink);
    background: transparent;
    font: inherit;
    cursor: pointer;
  }
  .part-select { padding-inline: var(--space-2); }
  .part-remove { justify-content: center; inline-size: var(--control-min); padding: 0; }
  .part-select strong { color: var(--accent); }
  .add { padding-inline: var(--space-2); }
  @media (min-width: 60.001rem) { .preview { align-self: stretch; contain: size; overflow-y: auto; } }
  .preview { border-inline-start: 1px solid var(--border); padding-inline-start: var(--space-4); }
  .snapshot { display: flex; gap: var(--space-1); align-items: baseline; margin-bottom: var(--space-3); font-size: var(--subsection-size); }
  .snapshot strong, .forecast strong { font-size: var(--stat-size); line-height: 1.2; }
  .snapshot b { color: var(--accent); margin-inline-start: var(--space-1); font-size: var(--control-size); }
  .snapshot span, .previous, .breakdown small, .explanation { color: var(--muted); }
  .breakdown small { display: block; font-size: var(--label-size); }
  .forecast { display: flex; justify-content: space-between; align-items: baseline; gap: var(--space-2); border-top: 1px solid var(--border); margin-top: var(--space-2); padding-top: var(--space-2); }
  .breakdown { margin: 0; padding-block-start: var(--space-2); border-block-start: 1px solid var(--border); }
  .breakdown > div { display: flex; justify-content: space-between; align-items: baseline; gap: var(--space-2); padding-block: var(--space-1); }
  .breakdown dd { flex-shrink: 0; margin: 0; font-weight: var(--weight-semibold); }
  .breakdown .previous { margin-inline-end: .2em; font-weight: var(--weight-regular); }
  .total { font-weight: var(--weight-semibold); }
  .explanation { margin: 0; }
  .damage-options { grid-column: 1 / -1; color: var(--muted); font-size: var(--caption-size); }
  .damage-options summary { cursor: pointer; }
  .damage-overrides { display: grid; gap: var(--space-2); }
  .damage-overrides label { display: grid; grid-template-columns: minmax(0, 1fr) minmax(6rem, 10rem); }
  .damage-overrides input { min-width: 0; }
  .problem, footer .problem { color: var(--error); }
  .choice { display: inline-flex; align-items: center; gap: var(--space-1); min-height: var(--control-min); margin-inline-end: var(--space-3); }
  footer {
    flex: none;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2) var(--space-4);
    padding: var(--space-2) var(--dialog-gutter);
    border-block-start: 1px solid var(--border);
    background: var(--surface);
  }
  footer p { margin: 0; color: var(--muted); font-size: var(--caption-size); }
  .footer-actions button[type="submit"] { display: grid; place-items: center; }
  .action-label { grid-area: 1 / 1; }
  .action-label.inactive { visibility: hidden; }
  .footer-actions { display: flex; flex-wrap: wrap; gap: var(--space-1); margin-inline-start: auto; }

  @media (max-width: 60rem) {
    .operation-panel { grid-template-columns: minmax(0, 1fr); }
    .preview { border-inline-start: 0; border-block-start: 1px solid var(--border); padding: var(--space-3) 0 0; }
  }
  @media (max-width: 35rem) {
    .damage-editor { grid-template-columns: minmax(0, 1fr); }
  }
  @media (max-width: 43rem) {
    .health-dialog { --dialog-gutter: var(--space-3); }
    .operation-panel { gap: var(--space-2); }
    .operation-tabs { gap: 0; }
    .operation-tabs button { padding-inline: var(--space-1); }

  }
  @media (max-width: 30rem) {
    .health-dialog { --control-min: 3rem; }
    .dialog-bar { padding-inline: var(--space-1); }
    .operation-tabs { flex: 1; }
    .operation-tabs button { flex: 1 1 auto; flex-direction: column; gap: 2px; font-size: 1rem; }
    .footer-actions { display: grid; width: 100%; grid-template-columns: auto minmax(0, 1fr); }

  }
</style>
