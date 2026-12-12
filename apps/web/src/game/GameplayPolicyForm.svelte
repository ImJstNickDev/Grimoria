<script lang="ts">
  import { onDestroy, untrack } from 'svelte';
  import { backstoryLabel, profileDetails, profileNotes } from '../builder/profile';
  import { campaignError, campaignPath, errorStatus } from '../campaigns/api';
  import { latestRequest } from '../campaigns/view';
  import { api } from '../ui/api';
  import { newCommandId } from './command';

  let {campaignId, characterId, revision, onUpdate}: {
    campaignId: string;
    characterId?: string;
    revision: number;
    onUpdate: () => void;
  } = $props();
  const heading = $props.id();
  const fields = [
    {key: 'currentHp', label: 'PF correnti'},
    {key: 'profile', label: 'Profilo del personaggio'},
  ] as const;
  const groups = [
    {key: 'hitPoints', label: 'Azioni sui PF', fields: [
      {key: 'setCurrent', label: 'Imposta PF correnti'},
      {key: 'heal', label: 'Applica una cura'},
      {key: 'damage', label: 'Applica danno'},
      {key: 'deathSave', label: 'Registra tiri salvezza contro morte'},
    ]},
    {key: 'runtime', label: 'Risorse, capacità e Ispirazione eroica', fields: [
      {key: 'spendResource', label: 'Usa una risorsa'},
      {key: 'recoverResource', label: 'Recupera una risorsa'},
      {key: 'convert', label: 'Converti risorse'},
      {key: 'spendInspiration', label: 'Usa Ispirazione eroica'},
      {key: 'assignInspiration', label: 'Destina l’Ispirazione in eccedenza'},
      {key: 'setFavorite', label: 'Modifica i preferiti offensivi'},
      {key: 'activateAbility', label: 'Attiva una capacità'},
      {key: 'endAbility', label: 'Termina una capacità'},
    ]},
    {key:'inventory',label:'Inventario ed economia',fields:[
      {key:'wallet',label:'Spendere e cambiare monete'},{key:'transferCoins',label:'Trasferire valuta'},
      {key:'offer',label:'Gestire offerte di oggetti'},{key:'drop',label:'Lasciare beni'},{key:'pickup',label:'Raccogliere da un deposito'},
      {key:'equip',label:'Equipaggiare beni'},{key:'attune',label:'Gestire la sintonia'},{key:'use',label:'Utilizzare oggetti'},
    ]},
    {key: 'profileFields', label: 'Campi del profilo', fields: [...profileDetails, ...profileNotes, {key: 'backstory', label: backstoryLabel}]},
  ] as const;
  type Actions<T> = Record<typeof fields[number]['key'], T>;
  type DetailGroup = typeof groups[number]['key'];
  type Details = Partial<Record<DetailGroup, Record<string, boolean>>>;
  type CampaignPolicy = {revision: number; membershipEpoch: string; outsideSession: boolean; legacyAsiFeats?: boolean; actions: Actions<boolean>; details?: Details};
  type CharacterPolicy = {revision: number; membershipEpoch: string; actions: Actions<boolean | null>; details?: Details};

  const campaignPolicyPath = $derived(`${campaignPath(campaignId)}/game/policy`);
  const targetPath = $derived(characterId
    ? `${campaignPath(campaignId)}/game/characters/${encodeURIComponent(characterId)}/policy`
    : campaignPolicyPath);
  const requests = latestRequest();
  let defaults = $state<CampaignPolicy | null>(null);
  let saved = $state<CampaignPolicy | CharacterPolicy | null>(null);
  let actions = $state<Actions<boolean | null>>({currentHp: null, profile: null});
  let details = $state<Record<DetailGroup, Record<string, boolean>>>({hitPoints: {}, profileFields: {}, runtime: {}, inventory:{}});
  let outsideSession = $state(false);
  let legacyAsiFeats = $state(false);
  let conflict = $state(false);
  let reading = $state(false);
  let writing = $state(false);
  let problem = $state('');
  let notice = $state('');
  let disposed = false;
  const dirty = $derived(saved !== null && (
    actions.currentHp !== saved.actions.currentHp || actions.profile !== saved.actions.profile
    || ('outsideSession' in saved && (outsideSession !== saved.outsideSession
      || legacyAsiFeats !== (saved.legacyAsiFeats ?? false)))
    || groups.some(group => group.fields.some(({key}) => details[group.key][key] !== saved?.details?.[group.key]?.[key]))
  ));

  function reset(next: CampaignPolicy | CharacterPolicy) {
    actions = {...next.actions};
    details = {hitPoints: {...next.details?.hitPoints}, profileFields: {...next.details?.profileFields}, runtime: {...next.details?.runtime}, inventory:{...next.details?.inventory}};
    if ('outsideSession' in next) {
      outsideSession = next.outsideSession;
      legacyAsiFeats = next.legacyAsiFeats ?? false;
    }
    conflict = false;
  }

  function setDetail(group: DetailGroup, key: string, value: string) {
    if (value === 'inherit') delete details[group][key];
    else details[group][key] = value === 'true';
  }

  async function load() {
    const request = requests.begin();
    reading = true;
    try {
      const campaign = api<CampaignPolicy>(campaignPolicyPath, {signal: request.signal});
      const individual = characterId ? api<CharacterPolicy>(targetPath, {signal: request.signal}) : undefined;
      const [nextDefaults, nextIndividual] = await Promise.all([campaign, individual]);
      if (!request.current()) return;
      const next = nextIndividual ?? nextDefaults;
      if (!dirty || saved?.membershipEpoch !== next.membershipEpoch) reset(next);
      else if (saved?.revision !== next.revision) conflict = true;
      saved = next;
      defaults = nextDefaults;
      problem = '';
    } catch (error) {
      if (!request.current()) return;
      if ([401, 403, 404].includes(errorStatus(error) ?? 0)) {
        saved = null;
        defaults = null;
      }
      problem = campaignError(error, 'Impossibile leggere i permessi di gioco.');
    } finally {
      if (request.current()) reading = false;
    }
  }

  $effect(() => {
    void revision;
    void targetPath;
    untrack(() => void load());
    return () => requests.cancel();
  });

  onDestroy(() => { disposed = true; });

  async function save(event: SubmitEvent) {
    event.preventDefault();
    if (!saved || !dirty || writing || reading || conflict) return;
    writing = true;
    notice = '';
    problem = '';
    try {
      const next = await api<CampaignPolicy | CharacterPolicy>(targetPath, {
        method: 'PUT',
        body: {
          protocolVersion: 1, commandId: newCommandId(), expectedRevision: saved.revision, expectedMembershipEpoch: saved.membershipEpoch,
          actions: {...actions}, details: {hitPoints: {...details.hitPoints}, profileFields: {...details.profileFields}, runtime: {...details.runtime}, inventory:{...details.inventory}},
          ...(!characterId && {outsideSession, legacyAsiFeats}),
        },
      });
      if (disposed) return;
      requests.cancel();
      reading = false;
      saved = next;
      reset(next);
      notice = 'Permessi salvati.';
      onUpdate();
    } catch (error) {
      if (disposed) return;
      if (errorStatus(error) === 409) {
        conflict = true;
        await load();
      } else {
        if ([401, 403, 404].includes(errorStatus(error) ?? 0)) onUpdate();
        problem = campaignError(error, 'Impossibile salvare i permessi di gioco.');
      }
    } finally {
      if (!disposed) writing = false;
    }
  }
</script>

<section class={characterId ? 'builder-card policy' : 'campaign-panel campaign-form-panel policy'} aria-labelledby={heading}
  data-pwa-update-blocked={dirty || writing ? '' : undefined}
  data-builder-dirty={dirty ? '' : undefined} data-builder-writing={writing ? '' : undefined}>
  {#if characterId}
    <h4 id={heading}>Permessi del personaggio</h4>
  {:else}
    <h3 id={heading}>Permessi di gioco</h3>
  {/if}

  {#if saved && defaults}
    <form class="campaign-form" onsubmit={save} aria-busy={writing}>
      {#if !characterId}
        <label for={heading + '-outside'}>Modifiche dei giocatori fuori sessione</label>
        <select id={heading + '-outside'} value={String(outsideSession)} disabled={writing}
          onchange={(event) => { outsideSession = event.currentTarget.value === 'true'; }}>
          <option value="false">Bloccate</option>
          <option value="true">Consentite secondo i permessi</option>
        </select>
        <label for={heading + '-legacy-asi-feats'}>Talenti facoltativi del 2014</label>
        <select id={heading + '-legacy-asi-feats'} value={String(legacyAsiFeats)} disabled={writing}
          aria-describedby={heading + '-legacy-asi-feats-help'}
          onchange={(event) => { legacyAsiFeats = event.currentTarget.value === 'true'; }}>
          <option value="false">Disattivati</option>
          <option value="true">Consentiti</option>
        </select>
        <p id={heading + '-legacy-asi-feats-help'} class="campaign-muted">
          Ai livelli di classe della stampa 2014 che prevedono un aumento dei punteggi di caratteristica,
          questa opzione permette di scegliere un talento al posto dell’aumento.
        </p>
      {/if}
      <fieldset disabled={writing}>
        <legend>{characterId ? 'Deroghe ai permessi della campagna' : 'Permessi predefiniti dei giocatori'}</legend>
        <div class="campaign-form-columns">
          {#each fields as {key, label} (key)}
            <div>
              <label for={heading + '-' + key}>{label}</label>
              <select id={heading + '-' + key} value={actions[key] === null ? 'inherit' : String(actions[key])}
                onchange={(event) => {
                  const value = event.currentTarget.value;
                  actions[key] = value === 'inherit' ? null : value === 'true';
                }}>
                {#if characterId}
                  <option value="inherit">Eredita · {defaults.actions[key] ? 'Consenti' : 'Blocca'}</option>
                {/if}
                <option value="true">Consenti</option>
                <option value="false">Blocca</option>
              </select>
            </div>
          {/each}
        </div>
      </fieldset>
      {#if characterId}
        <p class="campaign-muted">Fuori sessione, le modifiche dei giocatori sono {defaults.outsideSession ? 'consentite secondo i permessi' : 'bloccate'}.</p>
      {/if}
      <details class="builder-details field-permissions">
        <summary>Permessi per azione e campo</summary>
        <p class="campaign-muted">I permessi di dettaglio valgono quando l’azione corrispondente è consentita.</p>
        {#each groups as group (group.key)}
          <fieldset disabled={writing}>
            <legend>{group.label}</legend>
            <div class="campaign-form-columns">
              {#each group.fields as {key, label} (key)}
                <div>
                  <label for={heading + '-detail-' + key}>{label}</label>
                  <select id={heading + '-detail-' + key} value={details[group.key][key] === undefined ? 'inherit' : String(details[group.key][key])}
                    onchange={(event) => setDetail(group.key, key, event.currentTarget.value)}>
                    {#if characterId}
                      <option value="inherit">Eredita · {defaults.details?.[group.key]?.[key] === false ? 'Blocca' : 'Consenti'}</option>
                    {:else}
                      <option value="inherit">Predefinito · Consenti</option>
                    {/if}
                    <option value="true">Consenti</option>
                    <option value="false">Blocca</option>
                  </select>
                </div>
              {/each}
            </div>
          </fieldset>
        {/each}
      </details>
      {#if conflict}
        <p class="campaign-problem" role="alert">I permessi sono cambiati durante la modifica.</p>
      {/if}
      <div class="campaign-actions">
        <button type="submit" class="campaign-primary" disabled={!dirty || reading || writing || conflict || Boolean(problem)}>Salva permessi</button>
        {#if dirty || conflict}
          <button type="button" disabled={reading || writing} onclick={() => saved && reset(saved)}>
            {conflict ? 'Usa i permessi aggiornati' : 'Scarta modifiche'}
          </button>
        {/if}
      </div>
    </form>
  {:else if reading}
    <p class="campaign-muted" role="status">Caricamento dei permessi…</p>
  {/if}

  {#if problem}
    <p class="campaign-problem" role="alert">{problem}</p>
    <div class="campaign-actions"><button type="button" disabled={reading || writing} onclick={load}>Riprova</button></div>
  {/if}
  {#if notice}<p class="campaign-feedback" role="status">{notice}</p>{/if}
</section>

<style>
  .policy {
    display: grid;
    gap: .75rem;
  }

  .policy :is(h3, h4, p, fieldset) {
    margin: 0;
  }

  fieldset {
    min-inline-size: 0;
    padding: .5rem 0;
    border: 0;
  }

  legend {
    padding: 0;
    font-weight: 650;
  }

  .field-permissions {
    border-block: 1px solid var(--border);
  }

  .field-permissions summary {
    min-block-size: var(--control-min);
  }

  .field-permissions fieldset {
    margin-block: .75rem;
  }

  .campaign-form-columns {
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 13rem), 1fr));
  }
</style>
