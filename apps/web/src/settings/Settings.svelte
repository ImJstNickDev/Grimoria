<script lang="ts">
  import { ApiError, api, errorMessage } from '../ui/api';
  import { getModules, modulesPath, setModule, settingsPath } from './api';
  import type { Density, ModuleView, Scope, SettingsView } from './api';
  import ThemeChoice from './ThemeChoice.svelte';

  let { scope, campaignId, onUpdate }: {
    scope: Scope;
    campaignId?: string;
    onUpdate?: () => void;
  } = $props();

  let density = $state<SettingsView | null>(null);
  let entries = $state<ModuleView[]>([]);
  let selected = $state<Density | ''>('');
  let busy = $state(false);
  let error = $state('');
  let notice = $state('');
  let retry = $state(0);
  let controller: AbortController | undefined;

  const title = $derived({
    personal: 'Preferenze',
    campaign: 'Impostazioni della campagna',
    instance: 'Impostazioni dell’istanza',
  }[scope]);
  const defaultLabel = $derived({
    personal: 'Automatica',
    campaign: 'Usa il valore dell’istanza',
    instance: 'Usa il valore di base',
  }[scope]);
  const settings = $derived(settingsPath(scope, campaignId));
  const modules = $derived(scope === 'personal' ? null : modulesPath(campaignId));
  const dirty = $derived(density !== null && selected !== (density.density ?? ''));

  $effect(() => {
    const path = settings;
    const registry = modules;
    const attempt = new AbortController();
    controller = attempt;
    error = '';
    notice = '';
    density = null;
    entries = [];
    busy = false;
    void load(path, registry, attempt.signal, retry);
    return () => attempt.abort();
  });

  async function load(path: string, registry: string | null, signal: AbortSignal, _retry: number) {
    try {
      const [nextDensity, nextModules] = await Promise.all([
        api<SettingsView>(path, { signal }),
        registry ? getModules(registry, signal) : Promise.resolve({ modules: [] }),
      ]);
      if (signal.aborted) return;
      density = nextDensity;
      selected = nextDensity.density ?? '';
      entries = nextModules.modules;
    } catch (problem) {
      if (!signal.aborted) {
        error = errorMessage(problem, 'Impossibile caricare le impostazioni.');
      }
    }
  }

  async function saveDensity(event: SubmitEvent) {
    event.preventDefault();
    const signal = controller?.signal;
    if (!signal || busy) return;
    busy = true;
    error = '';
    notice = '';
    try {
      const updated = await api<SettingsView>(settings, {
        method: 'PUT', body: { density: selected || null }, signal,
      });
      if (signal.aborted) return;
      density = updated;
      selected = updated.density ?? '';
      notice = 'Densità salvata.';
      onUpdate?.();
    } catch (problem) {
      if (!signal.aborted) error = errorMessage(problem, 'Impossibile salvare la densità.');
    } finally {
      if (!signal.aborted) busy = false;
    }
  }

  async function saveModule(event: Event, module: ModuleView) {
    const select = event.currentTarget as HTMLSelectElement;
    const signal = controller?.signal;
    if (!modules || !signal || busy) return;
    const choice = select.value;
    const enabled = choice ? choice === 'true' : null;
    busy = true;
    error = '';
    notice = '';
    try {
      const updated = await setModule(modules, module.id, enabled, signal);
      if (signal.aborted) return;
      entries = updated.modules;
      notice = `${module.label} aggiornato.`;
      onUpdate?.();
    } catch (problem) {
      if (!signal.aborted) {
        select.value = module.override === null ? '' : String(module.override);
        error = problem instanceof ApiError && problem.status === 409
          ? problem.detail ?? 'Le dipendenze del modulo devono essere abilitate.'
          : errorMessage(problem, 'Impossibile aggiornare il modulo.');
      }
    } finally {
      if (!signal.aborted) busy = false;
    }
  }
</script>

<section class="settings" aria-label={title} data-pwa-update-blocked={busy || dirty ? '' : undefined}>
  {#if scope === 'personal'}
    <h2 class="shell-view-title">{title}</h2>
    <div class="shell-panel card"><ThemeChoice /></div>
  {/if}

  {#if error}
    <p class="shell-alert" role="alert">{error}</p>
  {/if}
  {#if notice}
    <p class="shell-hint" role="status">{notice}</p>
  {/if}

  {#if density}
    <div class="shell-panel card">
      <form class="density-controls" onsubmit={saveDensity} aria-busy={busy}>
        <label class="shell-field">
          Densità dell’interfaccia
          <select bind:value={selected} disabled={busy}>
            <option value="">{defaultLabel}</option>
            <option value="comfortable">Comoda</option>
            <option value="compact">Compatta</option>
          </select>
        </label>
        <button class="shell-button shell-primary" disabled={busy || !dirty}>
          Salva
        </button>
      </form>
      <p class="effective">
        <span>Densità effettiva</span>
        <strong>{density.effectiveDensity === 'compact' ? 'Compatta' : 'Comoda'}</strong>
      </p>
    </div>

    {#if modules && entries.length > 0}
      <div class="shell-panel card">
        <h3>Moduli</h3>
        <ul class="entries">
          {#each entries as module (module.id)}
            <li class="module-row">
              <div class="module-summary">
                <div class="module-identity">
                  <strong>{module.label}</strong>
                  <span class="module-status" class:available={module.available}>
                    {module.available ? 'Disponibile' : module.enabled ? 'Non disponibile' : 'Disabilitato'}
                  </span>
                </div>
                {#if module.dependencies.length}
                  <p class="shell-hint">
                    Richiede {module.dependencies.map(id => entries.find(entry => entry.id === id)?.label ?? id).join(', ')}.
                  </p>
                {/if}
              </div>
              <select
                aria-label={`Configurazione di ${module.label}`}
                value={module.override === null ? '' : String(module.override)}
                onchange={event => saveModule(event, module)}
                disabled={busy}
              >
                <option value="">Predefinita</option>
                <option value="true">Abilitata</option>
                <option value="false">Disabilitata</option>
              </select>
            </li>
          {/each}
        </ul>
      </div>
    {/if}
  {:else if error}
    <button class="shell-button shell-plain retry-settings" type="button" onclick={() => retry += 1}>Riprova</button>
  {:else}
    <p class="shell-hint" role="status">Caricamento delle impostazioni…</p>
  {/if}
</section>

<style>
  .settings {
    display: grid;
    gap: var(--settings-gap, 1rem);
    min-width: 0;
    container-type: inline-size;
  }

  :global([data-density='compact']) {
    --settings-gap: .65rem;
    --settings-padding: .85rem;
  }

  :global([data-density='comfortable']) {
    --settings-gap: 1rem;
    --settings-padding: 1.15rem;
  }

  h2, h3, p, ul {
    margin: 0;
  }

  h3 {
    margin-bottom: .65rem;
    color: var(--ink);
    font: 1.65rem/1.1 var(--heading);
  }

  p {
    overflow-wrap: anywhere;
  }

  .card {
    padding: var(--settings-padding, 1.15rem);
    border-radius: .55rem;
  }

  .density-controls {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: .55rem .85rem;
    align-items: end;
    width: min(100%, 33rem);
  }

  .density-controls button, .retry-settings {
    justify-self: start;
  }

  .shell-field {
    color: var(--muted);
  }

  .settings select {
    min-height: var(--control-min, 2.75rem);
    min-width: 0;
    width: 100%;
    padding: .5rem .65rem;
    border: 1px solid var(--border);
    border-radius: .35rem;
    color: var(--ink);
    background: var(--bg);
    font: 1rem/1.4 var(--sans);
  }

  select:disabled {
    color: var(--muted);
    cursor: not-allowed;
  }

  select:focus-visible {
    outline: 2px solid var(--focus, var(--gold));
    outline-offset: 3px;
  }

  .effective, .module-status {
    color: var(--muted);
    font-size: .82rem;
  }

  .effective {
    display: flex;
    flex-wrap: wrap;
    gap: .2rem .55rem;
    margin-top: .75rem;
  }

  .effective strong {
    color: var(--ink);
    font-weight: 600;
  }

  .entries {
    padding: 0;
    list-style: none;
  }

  .module-row {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    align-items: center;
    gap: .45rem .85rem;
    padding-block: .6rem;
    border-top: 1px solid var(--border);
  }

  .module-row:last-child {
    padding-bottom: 0;
  }

  .module-summary, .module-identity {
    min-width: 0;
    overflow-wrap: anywhere;
  }

  .module-identity {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: .15rem .65rem;
  }

  .module-identity strong {
    min-width: 0;
    color: var(--ink);
    font-weight: 600;
  }

  .module-status.available {
    color: var(--success);
  }

  @container (min-width: 26rem) {
    .density-controls {
      grid-template-columns: minmax(0, 1fr) max-content;
    }

    .module-row {
      grid-template-columns: minmax(0, 1fr) minmax(10rem, 13rem);
    }
  }
</style>
