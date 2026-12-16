<script lang="ts">
  import { errorMessage } from '../../ui/api';
  import AttackRedirectFields from '../../narrative/AttackRedirectFields.svelte';
  import { redirectReady, type AttackRedirect } from '../../narrative/rolls';
  import { applyCastAttackDefense, readCastAttackDefense, type AttestedCastTarget, type CastAttackDefenseOptions } from './api';

  let {campaignId, castId, revision}: {campaignId: string; castId: string; revision: number} = $props();
  let options = $state<CastAttackDefenseOptions>();
  let selected = $state<number | undefined>();
  let mode = $state<'melee' | 'ranged' | undefined>();
  let shieldHeld = $state<boolean | undefined>();
  let redirect = $state<AttackRedirect>();
  let attested = $state<AttestedCastTarget>();
  let busy = $state(false);
  let message = $state('');
  let error = $state('');
  const target = $derived(options?.targets.find(person => person.index === selected));
  const targetCharacterId = $derived(target?.kind === 'character' ? target.characterId
    : target?.kind === 'description' && attested?.kind === 'character' ? attested.id : undefined);
  $effect(() => {
    void revision;
    const ctl = new AbortController();
    readCastAttackDefense(campaignId, castId, ctl.signal).then(result => {
      if (!ctl.signal.aborted) options = result;
    }).catch(() => {
      if (!ctl.signal.aborted) options = undefined;
    });
    return () => ctl.abort();
  });
  async function apply() {
    if (!options || selected === undefined || !target || !mode || !redirectReady(redirect) || busy
        || (target.kind === 'description' && !attested?.withinRange)) return;
    busy = true;
    error = '';
    message = '';
    try {
      const deflected = !!redirect;
      const result = await applyCastAttackDefense(campaignId, castId, options, selected, mode, shieldHeld, redirect, attested);
      options.castRevision = result.castRevision;
      if (deflected || attested) {
        options.targets = options.targets.map(person => person.index === selected
          ? {...result.target, index: person.index, redirected: deflected || person.redirected} : person);
        redirect = undefined;
        attested = undefined;
      }
      const armor = result.contextualArmorClass;
      message = armor ? `${result.target.name} · CA ${armor.value} per questo attacco`
        : deflected ? `Nuovo bersaglio · ${result.target.name}` : 'Nessun bonus di CA contestuale applicabile.';
    } catch (cause) {
      error = errorMessage(cause, 'La finestra di difesa non è disponibile.');
    } finally { busy = false; }
  }
</script>

{#if options?.targets.length}
  <details>
    <summary>Difesa contro l’attacco</summary>
    <label>Bersaglio
      <select bind:value={selected} onchange={() => {redirect = undefined; attested = undefined; shieldHeld = undefined; message = '';}}>
        <option value={undefined}>Seleziona un bersaglio</option>
        {#each options.targets as person (person.index)}
          <option value={person.index}>{person.name}</option>
        {/each}
      </select>
    </label>
    {#if target?.kind === 'description'}
      <label>Bersaglio scelto al tavolo
        <select value={attested ? attested.kind + ':' + attested.id : ''} onchange={event => {
          const [kind, id] = event.currentTarget.value.split(':');
          attested = id && (kind === 'character' || kind === 'creature') ? {kind, id, withinRange: false} : undefined;
          redirect = undefined;
          shieldHeld = undefined;
        }}>
          <option value="">Attesta un bersaglio</option>
          {#each options.candidates as person (person.characterId)}
            <option value={'character:' + person.characterId}>{person.name}</option>
          {/each}
          {#each options.creatures as creature (creature.id)}
            <option value={'creature:' + creature.id}>{creature.name}</option>
          {/each}
        </select>
      </label>
      {#if attested}
        <label><input type="checkbox" bind:checked={attested.withinRange} /> Il bersaglio rientra nella portata dell’incantesimo</label>
      {/if}
    {/if}
    <label>Tipo di attacco
      <select bind:value={mode} onchange={() => { if (mode !== 'ranged') redirect = undefined; }}>
        <option value={undefined}>Non verificato al tavolo</option>
        <option value="melee">In mischia</option>
        <option value="ranged">A distanza</option>
      </select>
    </label>
    {#if target && mode === 'ranged' && (target.kind !== 'description' || attested)}
      {#if !target.redirected}
        <AttackRedirectFields {campaignId}
          candidates={options.candidates.filter(person => person.characterId !== targetCharacterId)}
          bind:value={redirect} />
      {/if}
      {#if !redirect && targetCharacterId}
        <label>Il bersaglio impugna lo scudo equipaggiato
          <select bind:value={shieldHeld}>
            <option value={undefined}>Non verificato al tavolo</option>
            <option value={true}>Sì</option>
            <option value={false}>No</option>
          </select>
        </label>
      {/if}
    {/if}
    <button type="button" disabled={busy || !target || !mode || !redirectReady(redirect)
      || (target.kind === 'description' && !attested?.withinRange)} onclick={apply}>
      {redirect ? 'Registra la reazione' : attested ? 'Conferma bersaglio' : 'Verifica la CA'}
    </button>
    {#if message}<p role="status">{message}</p>{/if}
    {#if error}<p role="alert">{error}</p>{/if}
  </details>
{/if}
