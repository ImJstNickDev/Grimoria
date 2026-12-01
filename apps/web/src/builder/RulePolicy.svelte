<script lang="ts">
  import { untrack } from 'svelte';
  import { latestRequest } from '../campaigns/view';
  import { dmError, readArmorMode, setArmorMode } from './dm-api';
  import type { ArmorMode } from './api';
  import './dm-controls.css';

  let {campaignId, isDm, revision = 0, onUpdate}: {
    campaignId: string;
    isDm: boolean;
    revision?: number;
    onUpdate?: () => void;
  } = $props();

  let saved = $state<ArmorMode | null>(null);
  let mode = $state<ArmorMode | null>(null);
  let reading = $state(false);
  let writing = $state(false);
  let problem = $state('');
  let notice = $state('');
  const requests = latestRequest();

  $effect(() => {
    void revision;
    const id = campaignId;
    if (isDm) untrack(() => void load(id));
    return () => requests.cancel();
  });

  async function load(id = campaignId) {
    const request = requests.begin();
    reading = true;
    problem = '';
    try {
      const current = await readArmorMode(id, request.signal);
      if (request.current()) {
        if (mode === saved || current.mode !== saved) mode = current.mode;
        saved = current.mode;
      }
    } catch (error) {
      if (request.current()) {
        mode = null;
        saved = null;
        problem = dmError(error, 'Impossibile leggere l’automazione della campagna.');
      }
    } finally {
      if (request.current()) reading = false;
    }
  }

  async function update(event: SubmitEvent) {
    event.preventDefault();
    if (!isDm || mode === null || mode === saved || writing || reading) return;
    writing = true;
    problem = '';
    notice = '';
    try {
      const current = await setArmorMode(campaignId, mode);
      saved = current.mode;
      mode = current.mode;
      notice = 'Automazione della Classe Armatura aggiornata.';
      onUpdate?.();
    } catch (error) {
      problem = dmError(error, 'Impossibile aggiornare la modalità.');
    } finally {
      writing = false;
    }
  }
</script>

{#if isDm}
  <section class="campaign-panel dm-controls" aria-labelledby="armor-policy-heading"
    data-pwa-update-blocked={writing || mode !== saved ? '' : undefined}>
    <h3 id="armor-policy-heading">Automazioni delle regole</h3>
    {#if mode !== null}
      <form class="campaign-form dm-editor" onsubmit={update}>
        <label for="armor-policy-mode">Classe Armatura</label>
        <select id="armor-policy-mode" bind:value={mode} disabled={reading || writing} aria-describedby="armor-policy-mode-help">
          <option value="manual">Manuale</option>
          <option value="assisted">Assistita</option>
          <option value="automatic">Automatica</option>
        </select>
        <p id="armor-policy-mode-help" class="campaign-muted">
          {#if mode === 'manual'}
            Il giocatore consulta la regola e riporta il valore stabilito al tavolo.
          {:else if mode === 'assisted'}
            Il Builder propone un valore che il giocatore può confermare.
          {:else}
            Il Builder applica il calcolo. Il Dungeon Master può registrare una correzione motivata.
          {/if}
        </p>
        <button type="submit" class="campaign-primary" disabled={mode === saved || reading || writing}>Salva automazione</button>
      </form>
    {:else if reading}
      <p class="campaign-muted" role="status">Consulta le impostazioni della campagna…</p>
    {:else if problem}
      <div class="campaign-actions"><button type="button" onclick={() => load()}>Riprova</button></div>
    {/if}
    {#if problem}<p class="campaign-problem" role="alert">{problem}</p>{/if}
    {#if notice}<p class="campaign-feedback" role="status">{notice}</p>{/if}
  </section>
{/if}
