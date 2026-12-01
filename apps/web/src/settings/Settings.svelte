<script lang="ts">
  import { ApiError, api, errorMessage } from '../ui/api';
  import { getModules, modulesPath, setModule, settingsPath } from './api';
  import type { Density, ModuleView, Scope, SettingsView } from './api';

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
    personal: 'Usa il valore della campagna o dell’istanza',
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
  {/if}

  {#if error}
    <p class="shell-alert" role="alert">{error}</p>
  {/if}
  {#if notice}
    <p class="shell-hint" role="status">{notice}</p>
  {/if}

  {#if density}
    <div class="shell-panel card">
      <form class="controls" onsubmit={saveDensity}>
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
      <p class="shell-hint effective">Densità effettiva per questo ambito: {density.effectiveDensity === 'compact' ? 'compatta' : 'comoda'}.</p>
    </div>

    {#if modules && entries.length > 0}
      <div class="shell-panel card">
        <h3>Moduli</h3>
        <ul class="entries">
          {#each entries as module (module.id)}
            <li class="controls">
              <div>
                <strong>{module.label}</strong>
                <p class="shell-hint module-note">{module.available ? 'Disponibile' : 'Non disponibile'}</p>
                {#if module.dependencies.length}
                  <p class="shell-hint module-note">
                    Richiede {module.dependencies.map(id => entries.find(entry => entry.id === id)?.label ?? id).join(', ')}.
                  </p>
                {/if}
              </div>
              <label class="shell-field">
                Configurazione di {module.label}
                <select
                  value={module.override === null ? '' : String(module.override)}
                  onchange={event => saveModule(event, module)}
                  disabled={busy}
                >
                  <option value="">Predefinita</option>
                  <option value="true">Abilitata</option>
                  <option value="false">Disabilitata</option>
                </select>
              </label>
            </li>
          {/each}
        </ul>
      </div>
    {/if}
  {:else if error}
    <button class="shell-button" type="button" onclick={() => retry += 1}>Riprova</button>
  {:else}
    <p class="shell-hint" role="status">Caricamento delle impostazioni…</p>
  {/if}
</section>

<style>
  .settings {
    display: grid;
    gap: var(--settings-gap, 1rem);
  }
  :global([data-density='compact']) {
    --settings-gap: .65rem;
    --settings-padding: .9rem;
  }
  :global([data-density='comfortable']) {
    --settings-gap: 1rem;
    --settings-padding: 1.3rem;
  }
  h2, h3, p, ul {
    margin: 0;
  }
  h3 {
    font: 1.55rem var(--heading);
  }
  .card {
    padding: var(--settings-padding, 1.3rem);
  }
  .controls {
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: .75rem 1rem;
  }
  .effective, .module-note {
    margin-top: .5rem;
  }
  .entries {
    padding: 0;
    list-style: none;
  }
  .entries li {
    align-items: center;
    border-top: 1px solid var(--border);
    margin-top: var(--settings-gap, 1rem);
    padding-top: var(--settings-gap, 1rem);
  }
  .shell-field {
    max-width: 100%;
  }
</style>
