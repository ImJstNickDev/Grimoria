<script lang="ts">
  import { newCommandId } from '../../game/command';
  import { abilityLabels, skillLabels } from '../../builder/labels';
  import type { Person } from '../model';
  import ConditionEditor from './ConditionEditor.svelte';
  import RewardFields from '../../game/inventory/RewardFields.svelte';
  import {blankReward,type Reward,type RewardKind} from '../../game/inventory/api';
  import BlockDocument from './BlockDocument.svelte';
  import TypedValue from './TypedValue.svelte';
  import Icon from '../../ui/Icon.svelte';
  import RevealArt from './RevealArt.svelte';
  import { blockOptions, choiceOptions, initialValue, slotTarget, type Block, type Condition, type Graph, type Parameter, type Primitive } from './graph';
  let { campaignId, graph, people, block, description, advanced = false, onChange }: {
    campaignId: string; graph: Graph; people: Person[]; block: Block; description: Primitive; advanced?: boolean; onChange: (patch: Record<string, unknown>) => void;
  } = $props();
  const choiceKinds = ['choice', 'multiple', 'vote'];
  const stats = { ability: abilityLabels, skill: Object.fromEntries(skillLabels.map(([id, , label]) => [id, label])) };
  const options = $derived(blockOptions(block.params.options));
  const characters = $derived(Array.isArray(block.params.characters) ? block.params.characters as string[] : []);
  const eligible = $derived(people.filter((person) => person.characterId));
  const currentValueType = $derived(graph.variables.find((item) => item.id === block.params.variable)?.type);
  let restartArt = $state(0);
  function visible(field: Parameter) {
    const { id } = field;
    const { kind, rollKind } = block.params;
    if (block.op === 'gameAction' && id === 'reward') return ['grantItem','grantCoins','revealProperty'].includes(String(block.params.operation));
    if (id === 'documentId' || id === 'versionId') return false;
    if (block.op === 'reveal' && id === 'secret') return !['image', 'document'].includes(String(kind));
    if (block.op === 'prompt' && id === 'options') return choiceKinds.includes(String(kind ?? 'choice'));
    if (block.op === 'prompt' && ['minSelections', 'maxSelections'].includes(id)) return kind === 'multiple';
    if (block.op === 'prompt' && ['quorum', 'minVotes', 'allowAbstain'].includes(id)) return kind === 'vote';
    if (block.op === 'prompt' && id === 'timeoutPolicy') return block.params.mode === 'timed' || typeof block.params.timeoutMs === 'number';
    if (block.op === 'prompt' && id === 'defaultOption') return block.params.timeoutPolicy === 'default';
    if (block.op === 'prompt' && id === 'condition') return block.params.mode !== 'individual';
    if (block.op === 'roll' && id === 'stat') return ['skill', 'save', 'ability'].includes(String(rollKind));
    if (block.op === 'wait') {
      if (id === 'durationMs') return !kind || kind === 'duration';
      if (id === 'event') return kind === 'event';
      if (id === 'condition') return kind === 'condition';
    }
    return true;
  }
  function updateOption(id: string, label: string) {
    onChange({ options: options.map((option) => option.id === id ? { ...option, label } : option) });
  }
  function initializeVariable(id: string) {
    const type = graph.variables.find((variable) => variable.id === id)?.type;
    onChange({ variable: id || undefined, ...(block.op === 'set' ? { value: type ? initialValue(type) : undefined, ...(type !== 'number' && type !== 'integer' ? { operation: 'assign' } : {}) } : {}) });
  }
  function setEnum(field: Parameter, value: string) {
    const patch: Record<string, unknown> = { [field.id]: value || undefined };
    if (block.op === 'gameAction' && field.id === 'operation') patch.reward = value === 'grantHeroicInspiration' ? undefined : blankReward(value as RewardKind);
    if (field.id === 'rollKind') patch.stat = undefined;
    if (field.id === 'kind' && block.op === 'prompt' && value !== 'multiple') { patch.minSelections = undefined; patch.maxSelections = undefined; }
    if (field.id === 'kind' && block.op === 'prompt' && value === 'vote' && (block.params.mode ?? 'individual') === 'individual') patch.mode = 'group';
    if (field.id === 'kind' && block.op === 'reveal') {
      if (['image', 'document'].includes(value)) patch.secret = undefined;
      else { patch.documentId = undefined; patch.versionId = undefined; }
    }
    onChange(patch);
  }
  function variableChoices(field: Parameter) {
    if (block.op === 'roll') return graph.variables.filter((item) => ['number', 'integer', 'rollResult'].includes(item.type));
    if (block.op !== 'prompt' || field.id !== 'variable') return graph.variables;
    const kind = block.params.kind;
    const compatible = kind === 'number' ? ['number', 'integer'] : kind === 'confirm' ? ['boolean'] : kind === 'multiple' ? ['choices', 'choiceSet'] : kind === 'text' ? ['text'] : ['choice'];
    return graph.variables.filter((item) => compatible.includes(item.type));
  }
</script>

{#each description.parameters.filter(visible) as field (field.id)}
  {@const value = block.params[field.id] ?? field.default}
  <div data-parameter={field.id} class="ns-parameter">
  {#if block.op === 'gameAction' && field.id === 'reward'}
    <RewardFields {campaignId} reward={(value as Reward | undefined) ?? blankReward(block.params.operation as RewardKind)} characters={eligible.map(person=>({id:person.characterId!,name:person.name}))} onChange={reward=>onChange({reward})} />
  {:else if field.type === 'document'}
    <BlockDocument {campaignId} params={block.params} {onChange} />
  {:else if field.type === 'characters'}
    <fieldset class="ne-character-picker"><legend>{field.label}</legend>
      {#each eligible as person (person.accountId)}
        {@const id = person.characterId!}
        <label class="n-check ne-character-option"><input type="checkbox" checked={characters.includes(id)} onchange={(event) => onChange({ [field.id]: event.currentTarget.checked ? [...characters, id] : characters.filter((current) => current !== id) })} />{#if person.illustrationUrl}<img src={person.illustrationUrl} alt="" />{/if}<span>{person.name}</span></label>
      {:else}<p class="n-empty">Nessun personaggio attivo.</p>{/each}
      {#if characters.some((id) => !eligible.some((person) => person.characterId === id))}<p class="ne-interaction-info">Alcuni personaggi scelti non sono più attivi.</p><button class="n-link" type="button" onclick={() => onChange({ [field.id]: characters.filter((id) => eligible.some((person) => person.characterId === id)) })}>Aggiorna la selezione</button>{/if}
    </fieldset>
  {:else if field.type === 'boolean'}
    <label class="n-check ne-switch"><input type="checkbox" checked={value === true} onchange={(event) => onChange({ [field.id]: event.currentTarget.checked })} />{field.label}</label>
  {:else if field.type === 'enum'}
    <label>{field.label}<select aria-label={field.label} value={value ?? ''} onchange={(event) => setEnum(field, event.currentTarget.value)}>
      {#if !field.default}<option value="">Scegli</option>{/if}
      {#each (field.values ?? []).filter((option) => (block.op !== 'set' || field.id !== 'operation' || option.id === 'assign' || ['number', 'integer'].includes(currentValueType ?? '')) && !(block.op === 'prompt' && block.params.kind === 'vote' && field.id === 'mode' && option.id === 'individual')) as option (option.id)}<option value={option.id}>{option.label}</option>{/each}
    </select></label>
    {#if block.op === 'reveal' && field.id === 'kind' && (value === 'image' || value === 'document')}<BlockDocument {campaignId} params={block.params} {onChange} imageOnly={value === 'image'} libraryOnly />{/if}
    {#if block.op === 'reveal' && field.id === 'animation' && value !== 'none'}
      <div class="ne-art-preview">{#key [value, restartArt].join('/')}
        <RevealArt animation={String(value)} animate />
      {/key}<button type="button" class="n-link" onclick={() => restartArt++}><Icon name="refresh-cw" size={15} />Ripeti l’animazione</button></div>
    {/if}
  {:else if field.type === 'options'}
    <fieldset class="ne-options">
      <legend>{field.label}</legend>
      {#each options as option, index (option.id)}
        {@const populated = slotTarget(graph, { from: block.id, port: 'option:' + option.id })}
        <div class="ne-option-field"><label>Opzione {index + 1}<input maxlength="160" value={option.label} oninput={(event) => updateOption(option.id, event.currentTarget.value)} /></label>
          <button type="button" aria-label={'Rimuovi opzione ' + (index + 1)} title={populated ? (advanced ? 'Conserva il ramo come collegamento da riparare' : 'Sposta o rimuovi prima il ramo') : 'Rimuovi opzione'} disabled={!!populated && !advanced} onclick={() => onChange({ options: options.filter((item) => item.id !== option.id) })}><Icon name="x" size={16} /></button>
        </div>
      {/each}
      <button type="button" class="n-link" onclick={() => onChange({ options: [...options, { id: 'opzione-' + newCommandId(), label: '' }] })}><Icon name="plus" size={16} />Aggiungi opzione</button>
    </fieldset>
  {:else if field.type === 'condition'}
    <fieldset class="ne-condition"><legend>{field.label}</legend><ConditionEditor {campaignId} {graph} condition={block.params.condition as Condition | undefined} onChange={(condition) => onChange({ condition })} /></fieldset>
  {:else if field.type === 'variable'}
    <label>{field.label}<select aria-label={field.label} value={value ?? ''} onchange={(event) => initializeVariable(event.currentTarget.value)}>
      <option value="">{field.required ? 'Scegli una variabile' : 'Nessuna variabile'}</option>
      {#each variableChoices(field) as variable (variable.id)}<option value={variable.id}>{variable.id} · {variable.scope === 'group' ? 'Gruppo' : 'Giocatore'}</option>{/each}
    </select></label>
  {:else if field.type === 'value' && currentValueType}
    <TypedValue {campaignId} label={field.label} type={currentValueType} {value} choices={choiceOptions(graph, String(block.params.variable ?? ''))} onChange={(next) => onChange({ [field.id]: next })} />
  {:else if field.type === 'integer'}
    {@const duration = field.id.endsWith('Ms')}
    {@const divisor = duration ? 1000 : 1}
    <label>{duration ? field.label.replace('(ms)', '(secondi)') : field.label}<input type="number" min={field.minimum !== undefined ? field.minimum / divisor : undefined} max={field.maximum !== undefined ? field.maximum / divisor : undefined} step={1 / divisor} value={typeof value === 'number' ? value / divisor : ''} oninput={(event) => {
      const number = event.currentTarget.valueAsNumber;
      onChange({ [field.id]: Number.isFinite(number) ? Math.round(number * divisor) : undefined });
    }} /></label>
  {:else if field.id === 'defaultOption'}
    <label>{field.label}<select aria-label={field.label} value={value ?? ''} onchange={(event) => onChange({ [field.id]: event.currentTarget.value || undefined })}><option value="">Scegli un’opzione</option>{#each options as option (option.id)}<option value={option.id}>{option.label}</option>{/each}</select></label>
  {:else if field.id === 'stat'}
    <label>{field.label}<select aria-label={field.label} value={value ?? ''} onchange={(event) => onChange({ stat: event.currentTarget.value || undefined })}>
      <option value="">Scegli</option>
      {#each Object.entries(block.params.rollKind === 'skill' ? stats.skill : stats.ability) as [id, label]}<option value={id}>{label}</option>{/each}
    </select></label>
  {:else if field.type === 'markdown' || field.id === 'secret'}
    <label>{field.label}<textarea rows="3" maxlength={field.maxLength} value={typeof value === 'string' ? value : ''} oninput={(event) => onChange({ [field.id]: event.currentTarget.value })}></textarea></label>
  {:else if field.type === 'text'}
    <label>{field.label}<input type="text" maxlength={field.maxLength} value={typeof value === 'string' ? value : ''} oninput={(event) => onChange({ [field.id]: event.currentTarget.value })} /></label>
  {/if}</div>
{/each}
