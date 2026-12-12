<script lang="ts">
  import { readEntry, readLanguage, searchCatalog, type CatalogItem, type CatalogLink } from '../../catalog/api';
  import { builderError } from '../../builder/api';
  import TypedFields from '../../catalog/homebrew/TypedFields.svelte';
  import Icon from '../../ui/Icon.svelte';
  import type { ItemInput, Secret, SecretField } from './api';

  let {
    campaignId,
    item,
    onChange,
  }: { campaignId: string; item: ItemInput; onChange: (item: ItemInput) => void } = $props();
  let query = $state(''),
    kind = $state(''),
    searching = $state(false),
    error = $state('');
  let matches = $state.raw<CatalogItem[]>([]);
  let choices = $state.raw<{name: string; variants: CatalogLink[]} | undefined>();
  let selecting: AbortController | undefined;
  let sourceName = $state('');
  $effect(() => {
    const ref = item.reference,
      id = campaignId;
    sourceName = '';
    if (!ref) return;
    const ctl = new AbortController();
    readEntry(id, ref, undefined, ctl.signal)
      .then((result) => {
        if (!ctl.signal.aborted) sourceName = result.name;
      })
      .catch(() => {});
    return () => ctl.abort();
  });
  const categories = [
    ['', 'Tutti i beni'],
    ['equipment', 'Dotazioni'],
    ['weapon', 'Armi'],
    ['armor', 'Armature'],
    ['magic-item', 'Oggetti magici'],
    ['item', 'Oggetti'],
  ];
  const secretFields: [SecretField, string][] = [
    ['text', 'Proprietà testuale'],
    ['name', 'Nome reale'],
    ['description', 'Descrizione reale'],
    ['reference', 'Identità nel Compendium'],
    ['mechanics', 'Regole e requisiti'],
    ['charges', 'Cariche'],
  ];
  $effect(() => {
    const q = query.trim(),
      group = kind,
      id = campaignId;
    matches = [];
    choices = undefined;
    error = '';
    searching = false;
    if (!q) return;
    searching = true;
    const ctl = new AbortController();
    const timer = setTimeout(async () => {
      try {
        const { language } = await readLanguage(id, ctl.signal);
        const result = await searchCatalog(
          id,
          { q, kind: group, offset: 0, source: '' },
          language,
          ctl.signal,
        );
        if (!ctl.signal.aborted)
          matches = result.items.filter((entry) =>
            [
              'weapon',
              'armor',
              'shield',
              'equipment',
              'item',
              'magic-item',
              'adventuring-gear',
              'tool',
              'gear',
            ].includes(entry.kind),
          );
      } catch (e) {
        if (!ctl.signal.aborted) error = builderError(e, 'Ricerca non disponibile.');
      } finally {
        if (!ctl.signal.aborted) searching = false;
      }
    }, 180);
    return () => {
      clearTimeout(timer);
      ctl.abort();
      selecting?.abort();
    };
  });
  function choose(reference: NonNullable<ItemInput['reference']>) {
    onChange({
      ...item,
      name: item.name?.trim() || undefined,
      description: item.description?.trim() || undefined,
      reference,
    });
    choices = undefined;
    query = '';
  }
  async function inspect(entry: CatalogItem) {
    selecting?.abort();
    const ctl = new AbortController();
    selecting = ctl;
    error = '';
    choices = undefined;
    try {
      const selected = await readEntry(campaignId, {
        releaseId: entry.releaseId,
        entryId: entry.id,
        packId: entry.packId,
        packVersion: entry.version,
        revision: entry.revision,
        includeLinks: true,
      }, undefined, ctl.signal);
      if (ctl.signal.aborted) return;
      if (selected.variants) {
        choices = { name: selected.name, variants: selected.variants };
      } else {
        choose({ entryId: selected.id, packId: selected.packId, packVersion: selected.version, revision: selected.revision });
      }
    } catch (e) {
      if (!ctl.signal.aborted) error = builderError(e, 'Voce del Compendium non disponibile.');
    }
  }
  function changeSecret(index: number, patch: Partial<Secret>) {
    onChange({ ...item, secrets: item.secrets?.map((row, i) => (i === index ? { ...row, ...patch } : row)) });
  }
</script>

<div class="inv-fields">
  <details class="inv-disclosure" open={Boolean(item.reference)}>
    <summary><Icon name="book-open" size={16} /> Dal Compendium</summary>
    {#if item.reference}
      <div class="inv-source">
        <span
          >{sourceName || 'Voce selezionata'} · {item.reference.packVersion} · rev. {item.reference
            .revision}</span
        ><button type="button" class="inv-link" onclick={() => onChange({ ...item, reference: undefined })}
          >Scollega</button
        >
      </div>
    {:else}
      <label
        >Categoria<select bind:value={kind}
          >{#each categories as [value, label]}<option {value}>{label}</option>{/each}</select
        ></label
      >
      <label
        >Cerca nel Compendium<input
          type="search"
          bind:value={query}
          placeholder="Nome dell’oggetto"
          maxlength="160"
        /></label
      >
      {#if searching}<small role="status">Ricerca in corso…</small>{:else if error}<small role="alert"
          >{error}</small
        >{:else if query.trim() && !matches.length}<small>Nessun bene corrispondente.</small>{/if}
      {#if choices}
        <p>Scegli una variante di {choices.name}.</p>
        {#if choices.variants.length}
          <ul class="inv-picks">
            {#each choices.variants as variant (variant.releaseId + variant.target)}
              <li><button type="button" onclick={() => choose({ entryId: variant.target, packId: variant.packId, packVersion: variant.packVersion, revision: variant.revision })}
                ><strong>{variant.name}</strong></button
              ></li>
            {/each}
          </ul>
        {:else}<small>Nessuna variante disponibile per questa voce.</small>{/if}
        <button type="button" class="inv-link" onclick={() => (choices = undefined)}>Torna ai risultati</button>
      {:else if matches.length}<ul class="inv-picks">
          {#each matches as entry (entry.releaseId + entry.id)}<li>
              <button type="button" onclick={() => inspect(entry)}
                ><strong>{entry.name}</strong><small>{entry.sourceName}</small></button
              >
            </li>{/each}
        </ul>{/if}
    {/if}
  </details>
  <label
    >Nome visibile<input
      value={item.name ?? ''}
      maxlength="160"
      oninput={(e) => onChange({ ...item, name: e.currentTarget.value || undefined })}
      placeholder="Anello d’argento"
    /></label
  >
  <label
    >Descrizione visibile<textarea
      rows="2"
      value={item.description ?? ''}
      maxlength="2000"
      oninput={(e) => onChange({ ...item, description: e.currentTarget.value })}
    ></textarea></label
  >
  {#if !item.reference}
    <details class="inv-disclosure">
      <summary>Regole dell’oggetto personalizzato</summary>
      <label
        >Categoria<select
          value={item.mechanics?.kind ?? ''}
          onchange={(e) => {
            const kind = e.currentTarget.value;
            onChange({
              ...item,
              mechanics: kind ? { kind, data: {} } : undefined,
              initialCharges: undefined,
            });
          }}
        >
          <option value="">Bene ordinario</option><option value="equipment">Equipaggiamento</option>
          <option value="weapon">Arma</option><option value="armor">Armatura</option><option value="shield"
            >Scudo</option
          ><option value="magic-item">Oggetto magico</option>
        </select></label
      >
      {#if item.mechanics}
        <TypedFields
          kind={item.mechanics.kind}
          data={item.mechanics.data}
          onChange={(data) => onChange({ ...item, mechanics: { kind: item.mechanics!.kind, data } })}
        />
      {/if}
    </details>
  {/if}
  {#if item.reference || item.mechanics?.data.charges}
    <label
      >Cariche iniziali per esemplare<input
        type="number"
        inputmode="numeric"
        min="0"
        step="1"
        value={item.initialCharges ?? ''}
        placeholder="Come da definizione"
        oninput={(e) =>
          onChange({
            ...item,
            initialCharges: e.currentTarget.value ? e.currentTarget.valueAsNumber : undefined,
          })}
      /></label
    >
  {/if}
  <details class="inv-disclosure">
    <summary
      ><Icon name="eye-off" size={16} /> Proprietà riservate{#if item.secrets?.length}
        ({item.secrets.length}){/if}</summary
    >
    {#each item.secrets ?? [] as secret, i}
      <fieldset class="inv-secret">
        <legend>Proprietà {i + 1}</legend>
        <label
          >Tipo<select
            value={secret.field}
            onchange={(e) =>
              changeSecret(i, { field: e.currentTarget.value as SecretField, value: undefined })}
            >{#each secretFields as [value, name]}<option {value}>{name}</option>{/each}</select
          ></label
        >
        <label
          >Etichetta<input
            maxlength="120"
            value={secret.label}
            oninput={(e) => changeSecret(i, { label: e.currentTarget.value })}
          /></label
        >
        {#if ['text', 'name', 'description'].includes(secret.field)}<label
            >Valore riservato<input
              maxlength="2000"
              value={secret.value ?? ''}
              oninput={(e) => changeSecret(i, { value: e.currentTarget.value })}
            /></label
          >{/if}
        <button
          type="button"
          class="inv-link"
          onclick={() => onChange({ ...item, secrets: item.secrets?.filter((_, j) => i !== j) })}
          >Rimuovi proprietà</button
        >
      </fieldset>
    {/each}
    <button
      type="button"
      class="inv-link"
      onclick={() =>
        onChange({ ...item, secrets: [...(item.secrets ?? []), { field: 'text', label: '', value: '' }] })}
      ><Icon name="plus" size={16} />Aggiungi proprietà</button
    >
  </details>
</div>
