<script lang="ts">
  import { tick, untrack } from 'svelte';
  import { errorStatus } from '../campaigns/api';
  import { latestRequest } from '../campaigns/view';
  import AdvancementReplacements from './AdvancementReplacements.svelte';
  import { catalogName, referenceKey } from './api';
  import type { BuildInput, CatalogOption, ChoiceReplacement, ChoiceView, EntryRef, Grant, Sheet } from './api';
  import { completeAdvancement, dmError, previewAdvancement } from './dm-api';
  import type { AdvancementInput, AdvancementPreview } from './dm-api';
  import { abilityChoiceLabel, abilityGroupLabel, abilityIncreaseLabel, diagnosticLabel } from './labels';
  import './dm-controls.css';

  let {campaignId, sheet, catalog, isOwner, onUpdate}: {
    campaignId: string;
    sheet: Sheet;
    catalog: readonly CatalogOption[];
    isOwner: boolean;
    onUpdate: () => void;
  } = $props();

  let opened = $state(false);
  let allocations = $state<Record<number, EntryRef>>({});
  let choices = $state<Record<string, string[]>>({});
  let replacements = $state<Record<string, ChoiceReplacement>>({});
  let hitPointRoll = $state<number | undefined>();
  let constitutionModifier = $state<number | undefined>();
  let preview = $state<AdvancementPreview | null>(null);
  let verified = $state<string | null>(null);
  let reading = $state(false);
  let writing = $state(false);
  let problem = $state('');
  let notice = $state('');
  let heading = $state<HTMLHeadingElement>();
  let launch = $state<HTMLButtonElement>();
  const requests = latestRequest();

  const advancement = $derived(sheet.lifecycle?.advancement);
  const writable = $derived(isOwner && sheet.status === 'active' && sheet.lifecycle?.deathState === 'alive' && !!advancement);
  const levelsToAssign = $derived(advancement
    ? Array.from({length: Math.max(0, advancement.toLevel - sheet.build.classes.length)}, (_, index) => sheet.build.classes.length + index + 1)
    : []);
  const availableClasses = $derived.by(() => {
    const classes = new Map(sheet.build.classes.map(reference => {
      const pin = sheet.references.find(candidate => referenceKey(candidate) === referenceKey(reference));
      return [classIdentity(reference), {reference, name: name(reference), sourceName: pin?.sourceName ?? reference.packId}];
    }));
    for (const option of catalog) {
      if (option.kind === 'class' && !classes.has(classIdentity(option.reference))) {
        classes.set(classIdentity(option.reference), option);
      }
    }
    return [...classes.values()];
  });
  const allAssigned = $derived(levelsToAssign.every(level => allocations[level] !== undefined));
  const needsConstitution = $derived(sheet.mode === 'transcription' && !sheet.build.abilities &&
    !('abilityScores' in sheet.state && sheet.state.abilityScores));
  const candidate = $derived.by(() => {
    if (!advancement || !allAssigned) return null;
    const hpRolls = {...sheet.build.hpRolls};
    if (hitPointRoll !== undefined) hpRolls[advancement.toLevel] = hitPointRoll;
    const build: BuildInput = {
      ...sheet.build,
      classes: [...sheet.build.classes, ...levelsToAssign.map(level => allocations[level])],
      choices: {...sheet.build.choices, ...choices},
      replacements: {...sheet.build.replacements, ...replacements},
      hpRolls,
    };
    return {
      revision: sheet.revision,
      advancementId: advancement.id,
      build,
      constitutionModifier: needsConstitution ? constitutionModifier : undefined,
    } satisfies AdvancementInput;
  });
  const fingerprint = $derived(candidate ? JSON.stringify(candidate) : null);
  const newChoices = $derived(preview?.evaluation.choices.filter(choice => choice.level === advancement?.toLevel) ?? []);
  const newReplacementRules = $derived(preview?.evaluation.replacements?.filter(rule => rule.level === advancement?.toLevel && rule.candidates.length > 0) ?? []);
  const applied = $derived(preview?.evaluation.appliedReplacements?.filter(replacement => replacement.level === advancement?.toLevel) ?? []);
  const additions = $derived(preview?.additions.filter(grant => !grant.benefit.entry ||
    !applied.some(replacement => grant.benefit.entry && referenceKey(grant.benefit.entry) === referenceKey(replacement.acquired))) ?? []);
  const canComplete = $derived(!!candidate && preview?.evaluation.complete && fingerprint === verified && !reading && !writing);
  const dirty = $derived(opened && (Object.keys(allocations).length > 0 || Object.keys(choices).length > 0 ||
    Object.keys(replacements).length > 0 || hitPointRoll !== undefined || constitutionModifier !== undefined));

  function reset() {
    allocations = {};
    choices = {};
    replacements = {};
    hitPointRoll = undefined;
    constitutionModifier = undefined;
    preview = null;
    verified = null;
    problem = '';
  }

  $effect(() => {
    void campaignId;
    void sheet.id;
    void advancement?.id;
    untrack(() => {
      opened = false;
      reset();
    });
    return () => requests.cancel();
  });

  $effect(() => {
    const input = candidate;
    const current = fingerprint;
    if (!writable || !opened || !input || !current) {
      reading = false;
      return;
    }
    const timer = setTimeout(() => void review(input, current), 180);
    reading = true;
    return () => {
      clearTimeout(timer);
      requests.cancel();
    };
  });

  function classIdentity(reference: EntryRef) {
    return `${reference.packId}/${reference.entryId}`;
  }

  function selectClass(level: number, key: string) {
    const option = availableClasses.find(choice => referenceKey(choice.reference) === key);
    if (option) allocations[level] = option.reference;
    else delete allocations[level];
    preview = null;
    choices = {};
    replacements = {};
    problem = '';
  }

  function selectChoice(group: ChoiceView, id: string, checked: boolean) {
    const selected = choices[group.id] ?? sheet.build.choices[group.id] ?? [];
    if (!checked) choices[group.id] = selected.filter(option => option !== id);
    else if (!selected.includes(id)) choices[group.id] = group.max === 1 ? [id] : [...selected, id];
  }

  function selectReplacement(id: string, replacement: ChoiceReplacement | undefined) {
    if (replacement) replacements[id] = replacement;
    else delete replacements[id];
  }

  async function toggle(open: boolean) {
    opened = open;
    reset();
    if (open) notice = '';
    await tick();
    (open ? heading : launch)?.focus();
  }

  async function review(input: AdvancementInput, serialized: string) {
    const request = requests.begin();
    reading = true;
    verified = null;
    problem = '';
    try {
      const result = await previewAdvancement(campaignId, sheet.id, input, request.signal);
      if (!request.current() || fingerprint !== serialized) return;
      preview = result;
      verified = serialized;
      const visibleChoices = new Set(result.evaluation.choices.map(choice => choice.id));
      for (const key of Object.keys(choices)) {
        if (!visibleChoices.has(key)) delete choices[key];
      }
      const visibleReplacements = new Set(result.evaluation.replacements?.map(replacement => replacement.id));
      for (const key of Object.keys(replacements)) {
        if (!visibleReplacements.has(key)) delete replacements[key];
      }
    } catch (error) {
      if (request.current()) problem = dmError(error, 'Impossibile verificare il prossimo livello.');
    } finally {
      if (request.current()) reading = false;
    }
  }

  function retry() {
    if (candidate && fingerprint) void review(candidate, fingerprint);
  }

  function name(ref: EntryRef) {
    const key = referenceKey(ref);
    return preview?.references?.find(option => referenceKey(option.reference) === key)?.name
      ?? catalogName(ref, catalog, sheet.references);
  }

  function benefitName(grant: Grant) {
    const benefit = grant.benefit;
    const increase = abilityIncreaseLabel(benefit.modifier);
    if (increase && benefit.modifier) {
      const score = preview?.evaluation.stats?.values[benefit.modifier.stat]?.value;
      return score === undefined ? increase : `${increase} · ${score}`;
    }
    return benefit.entry ? name(benefit.entry) : benefit.description ??
      ({resource: 'Risorsa', proficiency: 'Competenza', expertise: 'Maestria', weaponMastery: 'Maestria delle armi',
        modifier: 'Modificatore', rule: 'Regola', entry: 'Voce'})[benefit.kind];
  }

  async function complete(event: SubmitEvent) {
    event.preventDefault();
    if (!writable || !canComplete || !candidate) return;
    writing = true;
    problem = '';
    try {
      const updated = await completeAdvancement(campaignId, sheet.id, candidate);
      notice = `Livello ${updated.state.level ?? advancement?.toLevel} raggiunto.`;
      await toggle(false);
      onUpdate();
    } catch (error) {
      if (errorStatus(error) === 409) {
        preview = null;
        verified = null;
        onUpdate();
      }
      problem = dmError(error, 'Impossibile completare l’avanzamento.');
    } finally {
      writing = false;
    }
  }
</script>

{#if writable || notice}
  <section class="campaign-panel dm-controls" aria-labelledby="advancement-heading"
    data-pwa-update-blocked={dirty || writing ? '' : undefined}>
    <h3 id="advancement-heading" tabindex="-1" bind:this={heading}>Avanzamento del personaggio</h3>
    {#if writable && advancement}
      {#if opened}
        <form class="campaign-form dm-editor" onsubmit={complete}>
          <div class="dm-controls-heading">
            <h4>Dal livello {advancement.fromLevel} al livello {advancement.toLevel}</h4>
            <div class="campaign-actions">
              <button type="button" disabled={writing} onclick={() => toggle(false)}>Chiudi avanzamento</button>
            </div>
          </div>
          {#if levelsToAssign.length > 1}
            <p class="campaign-muted">Riporta le classi dei livelli già raggiunti dalla scheda originale.</p>
          {/if}
          {#each levelsToAssign as level (level)}
            <label for="advancement-class-{level}">{level === advancement.toLevel ? 'Classe del prossimo livello' : `Classe al livello ${level}`}</label>
            <select id="advancement-class-{level}" value={allocations[level] ? referenceKey(allocations[level]) : ''}
              onchange={(event) => selectClass(level, event.currentTarget.value)} disabled={writing}>
              <option value="">Scegli una classe</option>
              {#each availableClasses as option (referenceKey(option.reference))}
                <option value={referenceKey(option.reference)}>{option.name} · {option.sourceName}</option>
              {/each}
            </select>
          {/each}
          {#if needsConstitution}
            <label for="advancement-constitution">Modificatore di Costituzione</label>
            <input id="advancement-constitution" type="number" step="1" min="-5" max="10" bind:value={constitutionModifier}
              disabled={writing} aria-describedby="advancement-constitution-help" />
            <p class="campaign-muted" id="advancement-constitution-help">Riporta il modificatore della scheda per calcolare i punti ferita di questo livello.</p>
          {/if}
          {#if allAssigned}
            <label for="advancement-hp-roll">Risultato del dado vita fisico (facoltativo)</label>
            <input id="advancement-hp-roll" type="number" step="1" min="1" max="20" bind:value={hitPointRoll}
              disabled={writing} aria-describedby="advancement-hp-help" />
            <p class="campaign-muted" id="advancement-hp-help">Lascia il campo vuoto per usare il valore fisso della classe.</p>
          {/if}

          {#each newChoices as group (group.id)}
            {@const selected = choices[group.id] ?? sheet.build.choices[group.id] ?? []}
            <fieldset class="dm-choices" disabled={writing}>
              <legend>{group.step === 'abilities' ? abilityGroupLabel(group.label) : group.label}</legend>
              <p class="campaign-muted">{group.min === group.max ? `Scelte richieste: ${group.min}` : `Scelte da ${group.min} a ${group.max}`}</p>
              {#each group.options as option (option.id)}
                {@const checked = selected.includes(option.id)}
                <label class="dm-check">
                  <input type="checkbox" {checked} disabled={!checked && (!option.available || group.max === 0 || (group.max > 1 && selected.length >= group.max))}
                    onchange={(event) => selectChoice(group, option.id, event.currentTarget.checked)} />
                  <span>{group.step === 'abilities' ? abilityChoiceLabel(option) : option.name}{#if option.issues.length}<small>{diagnosticLabel(option.issues[0])}</small>{/if}</span>
                </label>
              {/each}
            </fieldset>
          {/each}
          {#each newReplacementRules as rule (rule.id)}
            <AdvancementReplacements {rule} value={replacements[rule.id]} disabled={writing}
              onChange={(replacement) => selectReplacement(rule.id, replacement)} />
          {/each}

          {#if preview}
            <section class="campaign-inline" aria-label="Riepilogo del prossimo livello">
              <h4>Riepilogo del prossimo livello</h4>
              <ul class="dm-review-list" aria-label="Livelli di classe">
                {#each preview.evaluation.classLevels as row (referenceKey(row.class))}
                  <li>{name(row.class)} · livello {row.level}</li>
                {/each}
              </ul>
              {#if preview.state?.hitPoints}
                <p>Punti ferita dopo l’avanzamento · <strong>{preview.state.hitPoints.current}/{preview.state.hitPoints.maximum}</strong></p>
              {/if}
              {#if additions.length}
                <p><strong>Nuove acquisizioni</strong></p>
                <ul class="dm-review-list">
                  {#each additions as grant}
                    <li>{benefitName(grant)} <small>Da {name(grant.source)}</small></li>
                  {/each}
                </ul>
              {/if}
              {#if applied.length}
                <p><strong>Sostituzioni</strong></p>
                <ul class="dm-review-list">
                  {#each applied as item (item.id)}
                    <li>{name(item.removed)} → {name(item.acquired)}</li>
                  {/each}
                </ul>
              {/if}
              {#if preview.evaluation.issues.length}
                <ul class="dm-review-list" aria-label="Indicazioni per completare il livello">
                  {#each preview.evaluation.issues as issue}
                    <li>{diagnosticLabel(issue)}</li>
                  {/each}
                </ul>
              {/if}
            </section>
          {/if}
          {#if reading}<p class="campaign-muted" role="status">Verifica delle scelte in corso…</p>{/if}
          {#if problem}
            <p class="campaign-problem" role="alert">{problem}</p>
            <div class="campaign-actions"><button type="button" disabled={reading || writing || !candidate} onclick={retry}>Verifica di nuovo</button></div>
          {/if}
          <button type="submit" class="campaign-primary" disabled={!canComplete}>Conferma il livello {advancement.toLevel}</button>
        </form>
      {:else}
        <div class="campaign-actions">
          <button type="button" class="campaign-primary" bind:this={launch} onclick={() => toggle(true)}>Completa il livello {advancement.toLevel}</button>
        </div>
      {/if}
    {/if}
    {#if notice}<p class="campaign-feedback" role="status">{notice}</p>{/if}
  </section>
{/if}
