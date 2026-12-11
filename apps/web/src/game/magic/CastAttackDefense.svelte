<script lang="ts">
  import { errorMessage } from '../../ui/api';
  import AttackRedirectFields from '../../narrative/AttackRedirectFields.svelte';
  import { redirectReady, type AttackRedirect } from '../../narrative/rolls';
  import { applyCastAttackDefense, readCastAttackDefense, type CastAttackDefenseOptions } from './api';

  let {campaignId, castId, revision}: {campaignId: string; castId: string; revision: number} = $props();
  let options = $state<CastAttackDefenseOptions>();
  let selected = $state<number | undefined>();
  let mode = $state<'melee' | 'ranged' | undefined>();
  let shieldHeld = $state<boolean | undefined>();
  let redirect = $state<AttackRedirect>();
  let busy = $state(false);
  let message = $state('');
  let error = $state('');
  const target = $derived(options?.targets.find(person => person.index === selected));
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
    if (!options || selected === undefined || !mode || !redirectReady(redirect) || busy) return;
    busy = true;
    error = '';
    message = '';
    try {
      const deflected = !!redirect;
      const result = await applyCastAttackDefense(campaignId, castId, options, selected, mode, shieldHeld, redirect);
      options.castRevision = result.castRevision;
      if (deflected && target) {
        target.redirected = true;
        if (redirect) target.characterId = redirect.characterId;
        target.name = result.target.name;
        redirect = undefined;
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
      <select bind:value={selected} onchange={() => {redirect = undefined; shieldHeld = undefined; message = '';}}>
        <option value={undefined}>Seleziona un bersaglio</option>
        {#each options.targets as person (person.index)}
          <option value={person.index}>{person.name}</option>
        {/each}
      </select>
    </label>
    <label>Tipo di attacco
      <select bind:value={mode} onchange={() => { if (mode !== 'ranged') redirect = undefined; }}>
        <option value={undefined}>Non verificato al tavolo</option>
        <option value="melee">In mischia</option>
        <option value="ranged">A distanza</option>
      </select>
    </label>
    {#if target && mode === 'ranged'}
      {#if !target.redirected}
        <AttackRedirectFields {campaignId}
          candidates={options.candidates.filter(person => person.characterId !== target?.characterId)}
          bind:value={redirect} />
      {/if}
      {#if !redirect}
        <label>Il bersaglio impugna lo scudo equipaggiato
          <select bind:value={shieldHeld}>
            <option value={undefined}>Non verificato al tavolo</option>
            <option value={true}>Sì</option>
            <option value={false}>No</option>
          </select>
        </label>
      {/if}
    {/if}
    <button type="button" disabled={busy || !target || !mode || !redirectReady(redirect)} onclick={apply}>
      {redirect ? 'Registra la reazione' : 'Verifica la CA'}
    </button>
    {#if message}<p role="status">{message}</p>{/if}
    {#if error}<p role="alert">{error}</p>{/if}
  </details>
{/if}
