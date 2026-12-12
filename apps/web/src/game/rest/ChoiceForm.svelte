<script lang="ts">
  import PrepareSpells from './PrepareSpells.svelte';
  import { referenceKey, type EntryRef } from '../../builder/api';
  import Leaf from '@lucide/svelte/icons/leaf';
  import Snowflake from '@lucide/svelte/icons/snowflake';
  import Sprout from '@lucide/svelte/icons/sprout';
  import Sun from '@lucide/svelte/icons/sun';
  const restIcons = {leaf: Leaf, snowflake: Snowflake, sprout: Sprout, sun: Sun};
  import { resourceName } from '../runtime/pages-model';
  import type { RuntimeConversion, RuntimeResource } from '../runtime-api';
  import { conversionAmounts, conversionCadence, conversionKey, needsConversionAttestation } from '../runtime/conversions';
  import {choiceName, choiceResolution, type Choice, type Resolution} from './model';
  let {choice, resources, sourceLabel, submit, canResolve = false, canSkip = false, busy = false, inspirationFull, manageInspiration}: {
    choice:Choice; resources:RuntimeResource[]; sourceLabel:(ref:EntryRef)=>string;
    inspirationFull?:boolean; manageInspiration?:()=>void; submit?:(resolution:Resolution)=>void; canResolve?:boolean; canSkip?:boolean; busy?:boolean;
  } = $props();
  let fields = $state<Record<string,string>>({});
  let confirmed = $state(false);
  const resolution = $derived(choiceResolution(choice, fields, confirmed));
  const uid = $props.id();
  function label(id:string) {
    const pool = resources.find(r => r.id === id);
    return pool ? resourceName(pool) : 'Risorsa';
  }
  function optionValue(conversion:RuntimeConversion) {
    return choice.kind === 'convertResources' ? conversionKey(conversion) : conversion.fromResourceId;
  }
</script>
<section class="choice" aria-labelledby={uid}>
  <h4 id={uid}>{choice.kind === 'restChoice' || choice.kind === 'replaceRestProficiency' || choice.kind === 'recoverSpellSlots' ? choice.plan.name : choiceName[choice.kind]}</h4>
  {#if choice.kind === 'spendHitDice'}
    <p>Inserisci le facce dei dadi tirati al tavolo. La cura include il modificatore di Costituzione ({choice.constitutionModifier >= 0 ? '+' : ''}{choice.constitutionModifier}).</p>
    {#each choice.dice as die (die.resourceId)}
      {#if canResolve}
        <label>d{die.faces} · {die.current}/{die.maximum} disponibili
          <input type="text" bind:value={fields[die.resourceId]} placeholder="Risultati separati da spazi" disabled={busy} />
        </label>
      {:else}<p>d{die.faces} · {die.current}/{die.maximum} disponibili</p>{/if}
    {/each}
    {#if choice.songFaces}<p>Se recuperi punti ferita con i Dadi Vita, puoi aggiungere il d{choice.songFaces} del Canto del Riposo.</p>{/if}
  {:else if choice.kind === 'restSong'}
    {#if canResolve}
      <label>Risultato del d{choice.faces} tirato al tavolo
        <input type="text" inputmode="numeric" bind:value={fields.song} disabled={busy} />
      </label>
    {:else}<p>Recupero con d{choice.faces}.</p>{/if}
  {:else if choice.kind === 'recoverHitDice'}
    <p>Distribuisci fino a {choice.limit} Dadi Vita tra le riserve.</p>
    {#each choice.dice as die (die.resourceId)}
      {#if canResolve}
        <label>d{die.faces} · {die.current}/{die.maximum} disponibili
          <input aria-label={'Dadi da recuperare d' + die.faces} type="number" min="0" max={Math.min(choice.limit,die.maximum-die.current)}
            value={fields[die.resourceId] ?? ''} disabled={busy} oninput={e => fields[die.resourceId] = e.currentTarget.value} />
        </label>
      {:else}<p>d{die.faces} · {die.current}/{die.maximum} disponibili</p>{/if}
    {/each}
  {:else if choice.kind === 'convertWildShape' || choice.kind === 'convertResources'}
    <p>La scelta o il salto avvia il recupero delle risorse coinvolte.</p>
    {#if !choice.conversions.length}<p>Conversione indisponibile in questo turno.</p>{/if}
    {#each choice.conversions as c (optionValue(c))}
      {@const from = resources.find(r => r.id === c.fromResourceId)}
      {@const to = resources.find(r => r.id === c.toResourceId)}
      {@const amounts = conversionAmounts(c)}
      {@const cadence = conversionCadence(c)}
      <p>{#if canResolve}<label><input type="radio" name={uid} value={optionValue(c)} bind:group={fields.from} disabled={busy} onchange={() => confirmed = false} />
        {label(c.fromResourceId)} → {label(c.toResourceId)}</label>
      {:else}{label(c.fromResourceId)} → {label(c.toResourceId)}{/if}</p>
      <p>{sourceLabel(c.source)}{cadence ? ` · ${cadence}` : ''}</p>
      {#if from && to}
        <p>{resourceName(from)} · {from.current}/{from.maximum} → {from.current - amounts.spend}/{from.maximum}<br/>
          {resourceName(to)} · {to.current}/{to.maximum} → {to.current + amounts.grant}/{to.maximum + Number(amounts.increasesCapacity) * amounts.grant}</p>
      {/if}
    {/each}
    {#if canResolve && choice.conversions.some(c => optionValue(c) === fields.from && needsConversionAttestation(c))}
      <label><input type="checkbox" bind:checked={confirmed} disabled={busy} />Confermo la conversione in questo turno</label>
    {/if}
  {:else if choice.kind === 'grantResourceful'}
    {#if inspirationFull === false}
      <p>Puoi registrare la nuova concessione di Ispirazione eroica.</p>
    {:else}
      <p>Assegna o scarta l’Ispirazione in eccedenza, poi registra la nuova concessione.</p>
      {#if manageInspiration}
        <button type="button" class="shell-button" disabled={busy} onclick={manageInspiration}>Gestisci Ispirazione eroica</button>
      {/if}
    {/if}
  {:else if choice.kind === 'meditateForKi'}
    {@const kiPool = resources.find(resource => resource.id === choice.resourceId)}
    <p>{sourceLabel(choice.source)} · Recuperi {choice.amount} punti Ki se hai meditato per almeno 30 minuti durante questo riposo.</p>
    {#if kiPool}<p>{kiPool.current}/{kiPool.maximum} → {Math.min(kiPool.maximum,kiPool.current + choice.amount)}/{kiPool.maximum}</p>{/if}
  {:else if choice.kind === 'recoverSorceryPoints'}
    <p>{sourceLabel(choice.source)} · Fino a {choice.limit} punti durante il riposo breve, una volta per riposo lungo.</p>
    {@const pointPool = resources.find(resource => resource.id === choice.resourceId)}
    {#if canResolve}
      <label>Punti Stregoneria da recuperare
        <input type="number" min="1" max={choice.limit} step="1" disabled={busy} value={fields.amount ?? ''}
          oninput={event => fields.amount = event.currentTarget.value} />
      </label>
      {#if pointPool && resolution?.kind === 'recoverSorceryPoints'}<p>{pointPool.current}/{pointPool.maximum} → {pointPool.current + resolution.amount}/{pointPool.maximum}</p>{/if}
    {/if}
  {:else if choice.kind === 'recoverSpellSlots'}
    <p>Somma i livelli degli slot da recuperare, fino a {choice.plan.budget}.
      {choice.plan.cadence === 'gameDay' ? 'Una volta per giorno di gioco.' : 'Una volta per riposo lungo.'}</p>
    {#each choice.plan.slots as slot (slot.resourceId)}
      {#if canResolve}
        <label>Livello {slot.level} · {slot.recoverable} da recuperare
          <input type="number" min="0" max={Math.min(slot.recoverable, Math.floor(choice.plan.budget / slot.level))}
            step="1" value={fields[slot.resourceId] ?? ''} disabled={busy}
            oninput={event => fields[slot.resourceId] = event.currentTarget.value} />
        </label>
      {:else}<p>Livello {slot.level} · {slot.recoverable} da recuperare</p>{/if}
    {/each}
    {#if canResolve && choice.plan.attestation}
      <label><input type="checkbox" bind:checked={confirmed} disabled={busy} />
        {choice.plan.attestation === 'studiedSpellbook' ? 'Ho studiato il libro degli incantesimi' : 'Ho meditato durante il riposo'}</label>
    {/if}
  {:else if choice.kind === 'recordPortent' || choice.kind === 'recordD20Substitution'}
    <p>{choice.kind === 'recordD20Substitution' ? choice.name : sourceLabel(choice.source)} · Tira {choice.count}d20 al tavolo e registra le facce.</p>
    {#if canResolve}<label>Risultati dei d20<input type="text" placeholder="Risultati separati da spazi" bind:value={fields.portent} disabled={busy} /></label>{/if}
  {:else if choice.kind === 'restChoice'}
    {@const active = choice.plan.options.find(option => option.key === choice.plan.current)}
    {@const selected = choice.plan.options.find(option => option.key === (fields.restOption || choice.plan.current))}
    {#if active}<p>Scelta attuale · <strong>{active.name}</strong></p>{/if}
    {#if canResolve}
      <fieldset class="rest-options" disabled={busy}>
        <legend>Mantieni o cambia la scelta</legend>
        {#each choice.plan.options as option (option.key)}
          {@const Glyph = option.icon && restIcons[option.icon]}
          <label>
            <input type="radio" name={uid + '-rest-option'} value={option.key}
              checked={(fields.restOption || choice.plan.current) === option.key}
              onchange={() => fields.restOption = option.key} />
            {#if Glyph}<Glyph size={16} aria-hidden="true" />{/if}
            <span>{option.name}</span>
          </label>
        {/each}
      </fieldset>
    {/if}
    {#if selected?.description}
      <details class="rest-effect">
        <summary>Effetto · {selected.name}</summary>
        {#if choice.plan.minimumLevel > 1}<p>Dal livello {choice.plan.minimumLevel}</p>{/if}
        <p>{selected.description}</p>
      </details>
    {/if}
    {#if canResolve}
      {#if choice.plan.proficiencyCount > 0 && choice.plan.candidates.length >= choice.plan.proficiencyCount}
        <fieldset class="rest-training" disabled={busy}>
          <legend>Competenze fino al prossimo riposo lungo</legend>
          {#each Array.from({length: choice.plan.proficiencyCount}, (_, index) => `training-${index}`) as field, index (field)}
            <label>
              <span>Competenza {index + 1}</span>
              <select bind:value={fields[field]}>
                <option value="">Nessuna</option>
                {#each choice.plan.candidates as candidate (referenceKey(candidate.reference))}
                  {@const key = referenceKey(candidate.reference)}
                  <option value={key} disabled={key !== fields[field] && Object.values(fields).includes(key)}>{candidate.name}</option>
                {/each}
              </select>
            </label>
          {/each}
        </fieldset>
      {/if}
      <label><input type="checkbox" bind:checked={confirmed} disabled={busy} />Ho completato la Trance</label>
    {/if}
  {:else if choice.kind === 'replaceRestProficiency'}
    <p>Competenza attuale · <strong>{choice.plan.current.name}</strong></p>
    {#if canResolve && choice.plan.candidates.length}
      <label>Scegli una nuova competenza
        <select bind:value={fields.replacement} disabled={busy}>
          <option value="">Seleziona un’abilità o uno strumento</option>
          {#each (['skill', 'tool'] as const) as category (category)}
            {@const options = choice.plan.candidates.filter(row => row.category === category)}
            {#if options.length}
              <optgroup label={category === 'skill' ? 'Abilità' : 'Strumenti'}>
                {#each options as option (referenceKey(option.reference))}
                  <option value={referenceKey(option.reference)}>{option.name}</option>
                {/each}
              </optgroup>
            {/if}
          {/each}
        </select>
      </label>
    {/if}
  {:else if choice.kind === 'prepareSpells'}
    <PrepareSpells classes={choice.classes} {canResolve} {busy} onResolve={submit} />
  {:else if choice.kind === 'acknowledgePreparation'}
    <p>Rivedi al tavolo gli incantesimi preparati.</p>
    {#each choice.sources as source}
      <p>{sourceLabel(source.reference)}{#if source.limit != null} · Fino a {source.limit} incantesimi{/if}</p>
    {/each}
  {/if}
  {#if submit}
    <div class="campaign-actions">
      {#if canResolve && choice.kind !== 'prepareSpells'}
        <button type="button" class="campaign-primary" disabled={busy || !resolution || (choice.kind === 'grantResourceful' && inspirationFull !== false)} onclick={() => resolution && submit?.(resolution)}>
          {choice.kind === 'acknowledgePreparation' ? 'Preparazione verificata'
            : choice.kind === 'meditateForKi' ? 'Ho meditato almeno 30 minuti'
            : choice.kind === 'grantResourceful' ? 'Registra la concessione'
            : choice.kind === 'replaceRestProficiency' ? 'Sostituisci competenza' : 'Conferma scelta'}
        </button>
      {/if}
      {#if canSkip}<button type="button" disabled={busy} onclick={() => submit?.({kind:'skip'})}>
        {choice.kind === 'replaceRestProficiency' ? 'Mantieni competenza' : 'Salta'}
      </button>{/if}
      {#if !canResolve && !canSkip}<p class="campaign-muted">In attesa della scelta del giocatore.</p>{/if}
    </div>
  {/if}
</section>
<style>
  .choice {border-block-start:1px solid var(--border);padding-block:var(--space-3)}
  h4 {font:1.12rem var(--heading);margin:0}
  p {margin:.45rem 0;color:var(--muted)}
  label {display:flex;align-items:center;flex-wrap:wrap;gap:var(--space-2);min-height:var(--control-min)}
  input[type='text'],input[type='number'] {min-width:0;width:min(100%,14rem);margin-inline-start:auto;border:1px solid var(--border-strong);padding:.5rem;color:var(--ink);background:var(--bg);border-radius:var(--radius-control)}
  input[type='number'] {width:4rem}
    .rest-options,.rest-training {margin:.75rem 0;padding:0;border:0;min-width:0}
  .rest-options {display:grid;grid-template-columns:repeat(auto-fit,minmax(8rem,1fr));gap:.25rem .75rem}
  .rest-options label {justify-content:start}
  .rest-effect {margin:.75rem 0}
  .rest-effect p {white-space:pre-line}
  .rest-training select {max-width:100%;margin-inline-start:auto}
  .campaign-actions {margin-top:var(--space-2)}
</style>
