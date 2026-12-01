<script lang="ts">
  import type { ChoiceReplacement, ReplacementView } from './api';
  import { diagnosticLabel } from './labels';

  let {rule, value, disabled, pending = false, onChange}: {
    rule: ReplacementView;
    value: ChoiceReplacement | undefined;
    disabled: boolean;
    pending?: boolean;
    onChange: (selection: ChoiceReplacement | undefined) => void;
  } = $props();

  const uid = $props.id();
  let original = $state('');
  const candidates = $derived(rule.candidates.flatMap(choice => choice.options.map(option => ({choice, option}))));
  const candidateKey = (choiceId: string, oldOption: string) => JSON.stringify([choiceId, oldOption]);
  const selected = $derived(candidates.find(({choice, option}) =>
    original === candidateKey(choice.id, option.id)));
  const alternatives = $derived(rule.options.filter(option =>
    option.id !== selected?.option.id &&
    (!option.entry || !selected?.option.entry || option.entry.entryId !== selected.option.entry.entryId ||
      option.entry.packId !== selected.option.entry.packId)));

  $effect(() => {
    if (value) original = candidateKey(value.choiceId, value.oldOption);
  });

  function selectOriginal(key: string) {
    original = key;
    if (value) onChange(undefined);
  }

  function selectNew(option: string) {
    if (!selected || !option) {
      onChange(undefined);
      return;
    }
    onChange({choiceId: selected.choice.id, oldOption: selected.option.id, newOption: option});
  }
</script>

<fieldset class="dm-choices" {disabled} aria-busy={pending}>
  <legend>{rule.kind === 'feat' ? 'Sostituzione di un talento' : 'Sostituzione di un incantesimo'}</legend>
  <div class="campaign-form dm-editor">
    <label for="{uid}-old">Voce attuale</label>
    <select id="{uid}-old" value={original} aria-disabled={pending || undefined} onchange={(event) => {
      if (pending) event.currentTarget.value = original;
      else selectOriginal(event.currentTarget.value);
    }}>
      <option value="">Mantieni le scelte attuali</option>
      {#each candidates as {choice, option} (candidateKey(choice.id, option.id))}
        <option value={candidateKey(choice.id, option.id)}>{option.name} · livello {choice.level}</option>
      {/each}
    </select>
    {#if selected}
      <label for="{uid}-new">Voce sostitutiva</label>
      <select id="{uid}-new" value={value?.newOption ?? ''} aria-disabled={pending || undefined} onchange={(event) => {
        if (pending) event.currentTarget.value = value?.newOption ?? '';
        else selectNew(event.currentTarget.value);
      }}>
        <option value="">Scegli una sostituzione</option>
        {#each alternatives as option (option.id)}
          <option value={option.id} disabled={!option.available}>
            {option.name}{option.issues[0] ? ` · ${diagnosticLabel(option.issues[0])}` : ''}
          </option>
        {/each}
      </select>
    {/if}
  </div>
</fieldset>
