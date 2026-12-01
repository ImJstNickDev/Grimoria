<script lang="ts">
  import { onDestroy } from 'svelte';
  import { builderError, catalogName, type Sheet } from './api';
  import { resourceLabel } from './labels';
  import { saveTranscribedDefinition, type TranscribedItem } from './transcription';

  let { campaignId, sheet, isDm }: {campaignId: string; sheet: Sheet; isDm: boolean} = $props();
  const uid = $props.id();
  const coins = [['cp', 'Rame'], ['sp', 'Argento'], ['ep', 'Electrum'], ['gp', 'Oro'], ['pp', 'Platino']] as const;
  const abilities = [
    ['strength', 'Forza'], ['dexterity', 'Destrezza'], ['constitution', 'Costituzione'],
    ['intelligence', 'Intelligenza'], ['wisdom', 'Saggezza'], ['charisma', 'Carisma'],
  ] as const;
  let writing = $state<string | null>(null);
  let saved = $state<Record<string, string>>({});
  let failures = $state<Record<string, string>>({});
  let pending: AbortController | null = null;
  const snapshot = $derived(sheet.state);
  const hits = $derived(snapshot.hitPoints);
  const derivedMaximum = $derived(sheet.evaluation?.stats?.values['hp.maximum']?.value);
  const resources = $derived(snapshot.resources ?? []);
  const items = $derived(snapshot.items ?? []);
  const effects = $derived(snapshot.effects ?? []);
  const corrections = $derived(snapshot.corrections ?? []);

  async function saveDefinition(item: TranscribedItem) {
    if (!isDm || item.reference || writing !== null || saved[item.id]) return;
    const controller = new AbortController();
    pending = controller;
    writing = item.id;
    failures[item.id] = '';
    try {
      const result = await saveTranscribedDefinition(campaignId, sheet.id, item.id, controller.signal);
      if (!controller.signal.aborted) saved[item.id] = result.created
        ? 'Definizione salvata. Puoi attivare il manuale che la contiene dal Compendium.'
        : 'Questa definizione è già disponibile nel Compendium.';
    } catch (error) {
      if (!controller.signal.aborted) failures[item.id] = builderError(error, 'Impossibile salvare la definizione.');
    } finally {
      if (!controller.signal.aborted) writing = null;
    }
  }

  onDestroy(() => pending?.abort());
</script>

<section class="builder-card" aria-labelledby={uid + '-current'} data-pwa-update-blocked={writing !== null ? '' : undefined}>
  <h4 id={uid + '-current'}>Stato della scheda</h4>
  {#if hits || derivedMaximum != null}
    <dl class="builder-stats">
      <div><dt>PF attuali</dt><dd>{hits?.current ?? derivedMaximum}</dd></div>
      <div><dt>PF massimi</dt><dd>{hits?.maximum ?? derivedMaximum}</dd></div>
      <div><dt>PF temporanei</dt><dd>{hits?.temporary ?? 0}</dd></div>
    </dl>
  {/if}
  {#if resources.length}
    <h5>Risorse</h5>
    <ul class="builder-detail-list">
      {#each resources as resource (resource.id)}
        {@const name = resource.name && resource.name !== resource.key ? resource.name : resourceLabel({key: resource.key ?? resource.kind, spellLevel: resource.slotLevel})}
        <li><strong>{name}</strong> · {resource.current} / {resource.maximum}</li>
      {/each}
    </ul>
  {/if}
  {#if snapshot.abilityScores}
    <h5>Punteggi trascritti</h5>
    <dl class="builder-stats">
      {#each abilities as [key, name] (key)}
        <div><dt>{name}</dt><dd>{snapshot.abilityScores[key]}</dd></div>
      {/each}
    </dl>
  {/if}
  {#if snapshot.coins}
    <h5>Monete</h5>
    <dl class="builder-stats">
      {#each coins as [key, name] (key)}
        <div><dt>{name}</dt><dd>{snapshot.coins[key]}</dd></div>
      {/each}
    </dl>
  {/if}
  {#if items.length}
    <h5>Inventario</h5>
    <ul class="builder-detail-list">
      {#each items as item (item.id)}
        <li>
          <strong>{item.name.trim() ? item.name : item.reference ? catalogName(item.reference, [], sheet.references) : 'Oggetto'}</strong> × {item.quantity}
          {#if item.description}<p class="builder-description">{item.description}</p>{/if}
          {#if isDm && !item.reference && sheet.mode === 'transcription'}
            <div class="campaign-actions">
              <button type="button" aria-label={`Salva nel Compendium: ${item.name}`} disabled={writing !== null || Boolean(saved[item.id])}
                onclick={() => saveDefinition(item)}>Salva definizione</button>
            </div>
            {#if failures[item.id]}<p class="campaign-problem" role="alert">{failures[item.id]}</p>{/if}
            {#if saved[item.id]}<p class="campaign-feedback" role="status">{saved[item.id]}</p>{/if}
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
  {#if effects.length}
    <h5>Effetti</h5>
    <ul class="builder-detail-list">
      {#each effects as effect (effect.id)}
        <li>
          <strong>{effect.name.trim() ? effect.name : effect.reference ? catalogName(effect.reference, [], sheet.references) : 'Effetto'}</strong>
          {#if effect.description}<p class="builder-description">{effect.description}</p>{/if}
        </li>
      {/each}
    </ul>
  {/if}
  {#if corrections.length}
    <h5>Correzioni annotate al tavolo</h5>
    <ul class="builder-detail-list">
      {#each corrections as correction (correction.id)}
        <li><strong>{correction.label}</strong> <span class="campaign-muted">{correction.value}</span></li>
      {/each}
    </ul>
  {/if}
</section>
