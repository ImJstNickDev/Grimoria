<script lang="ts">
  import { tick } from 'svelte';
  import { catalogName, referenceKey } from './api';
  import type { BuildInput, CatalogOption, EntryRef } from './api';

  let { build, options, level, disabled, onChange }: {
    build: BuildInput;
    options: CatalogOption[];
    level: number;
    disabled: boolean;
    onChange: (build: BuildInput) => void;
  } = $props();

  type ClassRun = { reference: EntryRef; start: number; count: number };
  const id = $props.id();
  const identity = [
    { field: 'species', label: 'Specie' },
    { field: 'background', label: 'Background' },
  ] as const;
  const classes = $derived(options.filter(option => option.kind === 'class'));
  const optionsByKey = $derived(new Map(options.map(option => [referenceKey(option.reference), option])));
  const remaining = $derived(Math.max(0, level - build.classes.length));
  const classRuns = $derived.by(() => {
    const runs: ClassRun[] = [];
    for (const [index, reference] of build.classes.entries()) {
      const previous = runs.at(-1);
      if (previous && referenceKey(previous.reference) === referenceKey(reference)) {
        previous.count += 1;
      } else {
        runs.push({ reference, start: index, count: 1 });
      }
    }
    return runs;
  });

  function changeIdentity(field: 'species' | 'background', key: string) {
    onChange({ ...build, [field]: optionsByKey.get(key)?.reference });
  }

  function editRun(run: ClassRun, count: number, reference = run.reference) {
    const before = build.classes.slice(0, run.start);
    const after = build.classes.slice(run.start + run.count);
    const added = Array.from({ length: count }, () => reference);
    onChange({ ...build, classes: [...before, ...added, ...after] });
  }

  function addClass(select: HTMLSelectElement) {
    const reference = optionsByKey.get(select.value)?.reference;
    select.value = '';
    if (reference && remaining > 0) {
      onChange({ ...build, classes: [...build.classes, reference] });
    }
  }

  async function removeClass(run: ClassRun) {
    editRun(run, 0);
    await tick();
    const next = classRuns.find(row => row.start >= run.start) ?? classRuns.at(-1);
    document.getElementById(next ? `${id}-class-${next.start}` : `${id}-add`)?.focus();
  }
</script>

<fieldset class="builder-card recorded-build" {disabled}>
  <legend class="builder-section-title">Specie, background e classi</legend>
  <div class="recorded-fields">
    {#each identity as { field, label } (field)}
      {@const reference = build[field]}
      {@const key = reference ? referenceKey(reference) : ''}
      <label class="shell-field">
        {label}
        <select value={key} onchange={(event) => changeIdentity(field, event.currentTarget.value)}>
          <option value="">Nessun riferimento</option>
          {#if reference && !optionsByKey.has(key)}
            <option value={key}>{catalogName(reference, options)} · Voce non disponibile</option>
          {/if}
          {#each options.filter(option => option.kind === field) as option (referenceKey(option.reference))}
            <option value={referenceKey(option.reference)}>{option.name} · {option.sourceName}</option>
          {/each}
        </select>
      </label>
    {/each}
  </div>

  <p class="campaign-muted" aria-live="polite">
    {build.classes.length} di {level} livelli di classe registrati. Puoi registrare i livelli che conosci.
  </p>

  {#each classRuns as run (run.start)}
    {@const key = referenceKey(run.reference)}
    <div class="recorded-fields class-fields">
      <label class="shell-field">
        Classe
        <select id={`${id}-class-${run.start}`} value={key} onchange={(event) => {
          const selected = optionsByKey.get(event.currentTarget.value)?.reference;
          if (selected) editRun(run, run.count, selected);
        }}>
          {#if !optionsByKey.has(key)}
            <option value={key}>{catalogName(run.reference, options)} · Voce non disponibile</option>
          {/if}
          {#each classes as option (referenceKey(option.reference))}
            <option value={referenceKey(option.reference)}>{option.name} · {option.sourceName}</option>
          {/each}
        </select>
      </label>
      <label class="shell-field">
        Livelli
        <select value={run.count} onchange={(event) => editRun(run, Number(event.currentTarget.value))}>
          {#each Array.from({ length: run.count + remaining }, (_, index) => index + 1) as count (count)}
            <option value={count}>{count}</option>
          {/each}
        </select>
      </label>
      <button type="button" class="shell-button" aria-label={`Rimuovi ${catalogName(run.reference, options)}`}
        onclick={() => removeClass(run)}>Rimuovi classe</button>
    </div>
  {/each}

  {#if remaining > 0 && classes.length > 0}
    <label class="shell-field">
      Aggiungi classe
      <select id={`${id}-add`} value="" onchange={(event) => addClass(event.currentTarget)}>
        <option value="">Scegli una classe</option>
        {#each classes as option (referenceKey(option.reference))}
          <option value={referenceKey(option.reference)}>{option.name} · {option.sourceName}</option>
        {/each}
      </select>
    </label>
  {:else if build.classes.length > level}
    <p class="campaign-problem" role="alert">Riduci i livelli di classe per rispettare il livello trascritto.</p>
  {/if}
</fieldset>

<style>
  .recorded-build {
    display: grid;
    gap: .75rem;
  }

  .recorded-fields {
    display: grid;
    min-width: 0;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 12rem), 1fr));
    gap: .7rem;
  }

  .class-fields {
    align-items: end;
    grid-template-columns: minmax(0, 1fr) minmax(5rem, auto) auto;
  }

  .recorded-build :is(label, select) {
    min-width: 0;
  }

  .recorded-build select {
    max-width: 100%;
  }

  @media (max-width: 600px) {
    .class-fields {
      grid-template-columns: minmax(0, 1fr) 5rem;
    }

    .class-fields button {
      grid-column: 1 / -1;
      justify-self: start;
    }
  }
</style>
