<script lang="ts">
  import { referenceKey } from '../../builder/api';
  import { errorMessage } from '../../ui/api';
  import { searchRuntimeForms, type RuntimeForm, type RuntimeOperation, type RuntimeTransformation } from '../runtime-api';

  let {ability, campaignId, characterId, isDm, writing, canActivate, canEnd, oncommand}: {
    ability: RuntimeTransformation; campaignId: string; characterId: string; isDm: boolean;
    writing: boolean; canActivate: boolean; canEnd: boolean; oncommand: (operation: RuntimeOperation) => Promise<void>;
  } = $props();

  let q = $state('');
  let editing = $state(false);
  let picked = $state('');
  let seen = $state(false);
  let confirmed = $state(false);
  let temporaryChoice = $state<'keep' | 'replace' | ''>('');
  let candidates = $state<RuntimeForm[]>([]);
  let learning = $state<RuntimeForm[]>([]);
  let error = $state('');
  const choices = $derived(ability.learning === 'known' ? ability.forms : candidates);
  const target = $derived(choices.find(row => referenceKey(row.form) === picked));
  const pending = $derived([...new Map([...learning, ...candidates].map(row => [referenceKey(row.form), row])).values()]);

  $effect(() => {
    if (!isDm || (!editing && ability.learning !== 'seen')) return;
    const search = q.trim();
    const ref = ability.reference;
    const campaign = campaignId;
    const character = characterId;
    const ctl = new AbortController();
    const timer = setTimeout(() => {
      void searchRuntimeForms(campaign, character, ref, search, ctl.signal).then(result => {
        if (!ctl.signal.aborted) { candidates = result.forms; error = ''; }
      }).catch(cause => {
        if (!ctl.signal.aborted) error = errorMessage(cause, 'Impossibile leggere le forme disponibili.');
      });
    }, 180);
    return () => { clearTimeout(timer); ctl.abort(); };
  });

  function toggle(row: RuntimeForm) {
    const key = referenceKey(row.form);
    if (learning.some(current => referenceKey(current.form) === key)) {
      learning = learning.filter(current => referenceKey(current.form) !== key);
    } else if (learning.length < (ability.knownForms ?? 0)) learning = [...learning, row];
  }

  function activate() {
    if (!target || (!ability.expectedTurn && !confirmed)) return;
    return oncommand({kind:'activateForm', input:{reference:ability.reference,
      selection:{form:target.form, temporaryChoice:temporaryChoice || undefined},
      expectedTurn:ability.expectedTurn, confirmedAtTable:confirmed, seen}});
  }
</script>

<section class="forms">
  <h3>{ability.name}</h3>
  {#if isDm && ability.learning === 'known'}
    <button class="shell-button" type="button" disabled={writing}
      onclick={() => { editing = !editing; if (editing) learning = ability.forms.slice(); }}>
      {editing ? 'Torna alla capacità' : 'Forme conosciute'}
    </button>
  {/if}
  {#if editing || (isDm && ability.learning === 'seen')}
    <label>Cerca nel bestiario <input type="search" bind:value={q} maxlength="80" /></label>
  {/if}
  {#if editing}
    <p>{learning.length} / {ability.knownForms}</p>
    <div class="form-list">
      {#each pending as row (referenceKey(row.form))}
        <label><input type="checkbox" checked={learning.some(current => referenceKey(current.form) === referenceKey(row.form))}
          disabled={writing} onchange={() => toggle(row)} /> {row.name}</label>
      {/each}
    </div>
    <button class="shell-button" type="button" disabled={writing || learning.length !== ability.knownForms}
      onclick={() => oncommand({kind:'learnForms', reference:ability.reference, forms:learning.map(row => row.form)})}>
      Conferma le forme conosciute
    </button>
  {:else}
    {#if canActivate && (ability.learning === 'known' || isDm)}
      <label>Forma
        <select bind:value={picked} disabled={writing || !choices.length}>
          <option value="">Scegli una forma</option>
          {#each choices as row (referenceKey(row.form))}
            <option value={referenceKey(row.form)}>{row.name}</option>
          {/each}
        </select>
      </label>
      {#if isDm && ability.learning === 'seen'}
        <label><input type="checkbox" bind:checked={seen} disabled={writing} /> Il personaggio ha già osservato questa forma.</label>
      {/if}
      {#if ability.offersTemporaryChoice}
        <label>Punti ferita temporanei
          <select bind:value={temporaryChoice} disabled={writing}>
            <option value="">Scegli la riserva</option>
            <option value="keep">Conserva i PF temporanei già presenti</option>
            <option value="replace">Usa i PF temporanei della forma</option>
          </select>
        </label>
      {/if}
    {/if}
    {#if !ability.expectedTurn && (canActivate || canEnd)}
      <label><input type="checkbox" bind:checked={confirmed} disabled={writing} /> Confermo l’azione al tavolo.</label>
    {/if}
    <div class="actions">
      {#if canActivate && (ability.learning === 'known' || isDm)}
        <button class="shell-button shell-primary" type="button"
          disabled={writing || !target || (!ability.expectedTurn && !confirmed) || (ability.learning === 'seen' && !seen) || (ability.offersTemporaryChoice && !temporaryChoice)}
          onclick={activate}>Assumi la forma</button>
      {/if}
      {#if canEnd && ability.activeEffectId}
        <button class="shell-button" type="button" disabled={writing || (!ability.expectedTurn && !confirmed)}
          onclick={() => oncommand({kind:'leaveForm', reference:ability.reference, expectedTurn:ability.expectedTurn, confirmedAtTable:confirmed})}>
          Termina la forma
        </button>
      {/if}
    </div>
  {/if}
  {#if error}<p class="campaign-problem" role="alert">{error}</p>{/if}
</section>

<style>
  .forms{display:grid;gap:.45rem;padding:.75rem;border:1px solid var(--border);border-radius:var(--radius-control)}
  h3,p{margin:0}
  h3{font:1.04rem/1.2 var(--heading)}
  label{display:flex;align-items:center;gap:.45rem}
  input,select{min-width:0}
  .form-list{display:grid;gap:.25rem;max-height:14rem;overflow:auto}
  .actions{display:flex;flex-wrap:wrap;gap:.45rem}
</style>
