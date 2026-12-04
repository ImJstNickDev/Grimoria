<script lang="ts">
  import { onDestroy, tick, untrack } from 'svelte';
  import { campaignError, campaignPath, errorStatus, type People } from '../campaigns/api';
  import { latestRequest, revealTargets } from '../campaigns/view';
  import { api } from '../ui/api';
  import { newCommandId } from './command';

  let {campaignId, characterId, revision, people, onUpdate}: {
    campaignId: string;
    characterId: string;
    revision: number;
    people: People;
    onUpdate: () => void;
  } = $props();
  const fieldLabel = {name: 'Nome', illustration: 'Illustrazione', class: 'Classe', level: 'Livello'};
  type Field = keyof typeof fieldLabel;
  type Audience = {audience: 'campaign'} | {audience: 'character'; targetId: string};
  type Grant = {field: Field} & Audience;
  type Disclosures = {availableFields: Field[]; grants: Grant[]; illustrationToken: string | null; membershipEpoch: string};
  const groupLabel = 'Personaggi attivi';
  const id = $props.id();
  const requests = latestRequest();
  const characterPath = $derived(`${campaignPath(campaignId)}/characters/${encodeURIComponent(characterId)}`);
  const targets = $derived(revealTargets(people.people.filter(person => person.role === 'player'), people.viewerAccountId));
  let open = $state(false);
  let view = $state<Disclosures | null>(null);
  let field = $state<Field>('name');
  let recipient = $state('');
  let fieldSelect = $state<HTMLSelectElement>();
  let reading = $state(false);
  let writing = $state(false);
  let problem = $state('');
  let loadProblem = $state('');
  let notice = $state('');
  let disposed = false;

  const activeGrants = $derived((view?.grants ?? []).flatMap(grant => {
    const label = grant.audience === 'campaign' ? groupLabel : targets.find(target => target.id === grant.targetId)?.label;
    return label ? [{grant, label, key: `${grant.field}:${grant.audience === 'campaign' ? 'campaign' : grant.targetId}`}] : [];
  }));
  const validRecipient = $derived(recipient === 'campaign' ? targets.length > 0 : targets.some(target => target.id === recipient));
  const alreadyRevealed = $derived(activeGrants.some(({grant}) =>
    grant.field === field && grant.audience === 'character' && grant.targetId === recipient));

  function accept(next: Disclosures) {
    if (view && view.membershipEpoch !== next.membershipEpoch) {
      recipient = '';
    }
    if (field === 'illustration' && view?.illustrationToken !== next.illustrationToken) recipient = '';
    view = next;
    if (!next.availableFields.includes(field)) field = next.availableFields[0] ?? 'name';
  }

  async function load() {
    const request = requests.begin();
    reading = true;
    loadProblem = '';
    try {
      const next = await api<Disclosures>(`${characterPath}/disclosures`, {signal: request.signal});
      if (request.current()) accept(next);
    } catch (error) {
      if (!request.current()) return;
      view = null;
      loadProblem = campaignError(error, 'Impossibile leggere le rivelazioni del personaggio.');
    } finally {
      if (request.current()) reading = false;
    }
  }

  $effect(() => {
    if (!open) return;
    void revision;
    void characterPath;
    untrack(() => void load());
    return () => requests.cancel();
  });

  onDestroy(() => { disposed = true; });

  async function changeGrant(method: 'PUT' | 'DELETE', grant: Grant) {
    if (!view || writing || reading) return;
    writing = true;
    problem = '';
    notice = '';
    try {
      const next = await api<Disclosures>(`${characterPath}/disclosures`, {
        method, body: {
          protocolVersion: 1, commandId: newCommandId(), expectedMembershipEpoch: view.membershipEpoch, ...grant,
          ...(grant.field === 'illustration' && {expectedIllustrationToken: view.illustrationToken}),
        },
      });
      if (disposed) return;
      requests.cancel();
      reading = false;
      accept(next);
      notice = method === 'DELETE' ? 'Rivelazione revocata.' : 'Dato rivelato.';
      onUpdate();
    } catch (error) {
      if (disposed) return;
      problem = campaignError(error, method === 'DELETE' ? 'Impossibile revocare la rivelazione.' : 'Impossibile rivelare il dato.');
      if ([401, 403, 404, 409].includes(errorStatus(error) ?? 0)) onUpdate();
    } finally {
      if (!disposed) {
        writing = false;
        if (method === 'DELETE' && notice) {
          await tick();
          fieldSelect?.focus({preventScroll: true});
        }
      }
    }
  }

  function reveal(event: SubmitEvent) {
    event.preventDefault();
    if (!validRecipient || alreadyRevealed || !view?.availableFields.includes(field)) return;
    const audience: Audience = recipient === 'campaign' ? {audience: 'campaign'} : {audience: 'character', targetId: recipient};
    void changeGrant('PUT', {field, ...audience});
  }

</script>

<details class="builder-card builder-details disclosures" bind:open
  data-pwa-update-blocked={writing ? '' : undefined} data-builder-writing={writing ? '' : undefined}>
  <summary>Rivelazioni</summary>
  {#if open}
    <div class="disclosure-body" aria-busy={writing}>
      {#if view}
        {#if targets.length && view.availableFields.length}
          <form class="campaign-form reveal-form" onsubmit={reveal}>
            <div class="campaign-form-columns">
              <div>
                <label for={id + '-field'}>Dato da rivelare</label>
                <select id={id + '-field'} bind:value={field} bind:this={fieldSelect} disabled={writing}>
                  {#each view.availableFields as option (option)}<option value={option}>{fieldLabel[option]}</option>{/each}
                </select>
              </div>
              <div>
                <label for={id + '-recipient'}>Destinatario</label>
                <select id={id + '-recipient'} bind:value={recipient} disabled={writing} aria-describedby={id + '-audience-help'}>
                  <option value="">Scegli destinatario</option>
                  <option value="campaign">{groupLabel}</option>
                  {#each targets as target (target.id)}<option value={target.id}>{target.label}</option>{/each}
                </select>
              </div>
            </div>
            <p class="campaign-muted" id={id + '-audience-help'}>
              {#if alreadyRevealed}Dato già rivelato a questo personaggio.
              {:else}La rivelazione al gruppo raggiunge i personaggi attivi al momento della scelta.{/if}
            </p>
            <button type="submit" class="campaign-primary" disabled={writing || reading || !validRecipient || alreadyRevealed}>Rivela</button>
          </form>
        {:else}
          <p class="campaign-muted">Per rivelare un dato serve almeno un altro personaggio attivo.</p>
        {/if}

        {#if activeGrants.length}
          <section aria-labelledby={id + '-grants'}>
            <h4 id={id + '-grants'}>Dati rivelati</h4>
            <ul class="campaign-records">
              {#each activeGrants as {grant, label, key} (key)}
                <li class="campaign-record campaign-record-line campaign-action-line">
                  <div>
                    <strong>{fieldLabel[grant.field]}</strong>
                    <p class="campaign-muted">{label}</p>
                  </div>
                  <button type="button" aria-label={`Revoca ${fieldLabel[grant.field].toLowerCase()} per ${label}`}
                    disabled={writing || reading} onclick={() => changeGrant('DELETE', grant)}>Revoca</button>
                </li>
              {/each}
            </ul>
          </section>
        {/if}
      {:else if reading}
        <p class="campaign-muted" role="status">Caricamento delle rivelazioni…</p>
      {/if}
      {#if loadProblem}
        <p class="campaign-problem" role="alert">{loadProblem}</p>
        <div class="campaign-actions"><button type="button" disabled={reading || writing} onclick={load}>Riprova</button></div>
      {/if}
      {#if problem}<p class="campaign-problem" role="alert">{problem}</p>{/if}
      {#if notice}<p class="campaign-feedback" role="status">{notice}</p>{/if}
    </div>
  {/if}
</details>

<style>
  summary {
    min-block-size: var(--control-min);
  }

  .disclosure-body {
    display: grid;
    gap: .75rem;
  }

  .reveal-form {
    padding-block: .75rem;
    border-block-end: 1px solid var(--border);
  }

  .disclosure-body :is(h4, p) {
    margin: 0;
  }

  .campaign-form-columns {
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 12rem), 1fr));
  }
</style>
