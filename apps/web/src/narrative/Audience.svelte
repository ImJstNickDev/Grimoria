<script lang="ts">
  import { untrack } from 'svelte';
  import { type Person, type Target } from './model';
  let {
    people,
    targets = $bindable(),
    all = $bindable(false),
    charactersOnly = false,
  }: { people: Person[]; targets: Target[]; all?: boolean; charactersOnly?: boolean } = $props();
  let scope = $state<'character' | 'account'>(
    untrack(() => (targets.some((target) => target.characterId === null) ? 'account' : 'character')),
  );
  const accountScope = $derived(!charactersOnly && scope === 'account');
  const eligible = $derived(people.filter((p) => accountScope || p.characterId));
  function select(person: Person) {
    if (targets.some((t) => t.accountId === person.accountId))
      targets = targets.filter((t) => t.accountId !== person.accountId);
    else
      targets = [
        ...targets,
        { accountId: person.accountId, characterId: accountScope ? null : person.characterId },
      ];
    all = false;
  }
</script>

<fieldset class="n-audience">
  <legend>Destinatari</legend>
  {#if !charactersOnly}
    <label>
      Conoscenza legata a<select
        bind:value={scope}
        onchange={() => {
          targets = [];
          all = false;
        }}
      >
        <option value="character">Personaggio attivo</option><option value="account">Account</option>
      </select>
    </label>
  {/if}
  <label class="n-check n-all">
    <input
      type="checkbox"
      checked={all}
      onchange={(e) => {
        all = e.currentTarget.checked;
        targets = all
          ? eligible.map((p) => ({ accountId: p.accountId, characterId: accountScope ? null : p.characterId }))
          : [];
      }}
    />Tutti i destinatari
  </label>
  {#each eligible as person (person.accountId)}
    <label class="n-check n-person">
      <input
        type="checkbox"
        checked={targets.some((t) => t.accountId === person.accountId)}
        onchange={() => select(person)}
      />
      {#if person.illustrationUrl}<img src={person.illustrationUrl} alt="" />{/if}<span>
        {accountScope ? (person.accountName ?? person.name) : person.name}
      </span>
    </label>
  {:else}<p class="n-empty">Nessun destinatario disponibile.</p>{/each}
</fieldset>
