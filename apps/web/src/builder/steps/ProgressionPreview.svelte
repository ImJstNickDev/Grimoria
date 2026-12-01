<script lang="ts">
  import type { EntryRef } from '../api';
  import { declaredProgression } from '../origin-progression';
  import type { ChoiceEntryReader } from './choice-entry-reader';
  import EntryDetails from './EntryDetails.svelte';

  let {campaignId, catalogRevision, reference, classLevel, unlock, futureOnly = false, showMetadata = true, readDetails}: {
    campaignId: string;
    catalogRevision?: number;
    reference: EntryRef;
    classLevel: number;
    unlock?: number;
    futureOnly?: boolean;
    showMetadata?: boolean;
    readDetails?: ChoiceEntryReader['read'];
  } = $props();
  const id = $props.id();
  let open = $state('');
</script>

<EntryDetails {campaignId} {catalogRevision} {reference} {showMetadata} {readDetails}>
  {#snippet children(detail)}
    {@const rows = declaredProgression(detail, unlock).filter(row => !futureOnly || row.level > classLevel)}
    {#if rows.length}
      <ol class="builder-detail-list progression-preview" aria-label="Progressione della voce">
        {#each rows as row (row.level)}
          <li>
            <strong>Livello di classe {row.level}</strong>
            <span class="campaign-muted">{row.level > classLevel ? 'Futuro' : 'Nel livello previsto'}</span>
            <ul class="progression-links">
              {#each row.entries as entry (`${entry.releaseId}/${entry.target}/${entry.revision}`)}
                {@const key = `${row.level}/${entry.releaseId}/${entry.target}/${entry.revision}`}
                <li>
                  <details name={id} ontoggle={(event) => {
                    if (event.currentTarget.open) open = key;
                    else if (open === key) open = '';
                  }}>
                    <summary>{entry.name}</summary>
                    {#if open === key}
                      <EntryDetails {campaignId} {catalogRevision} reference={{entryId: entry.target, packId: entry.packId,
                        packVersion: entry.packVersion, revision: entry.revision, releaseId: entry.releaseId}} />
                    {/if}
                  </details>
                </li>
              {/each}
            </ul>
            {#each row.rules as rule}<p>{rule}</p>{/each}
            {#if row.choices}<span class="campaign-muted">{row.choices === 1 ? '1 scelta' : `${row.choices} scelte`}</span>{/if}
            {#if row.replacements}<span class="campaign-muted">{row.replacements === 1 ? '1 sostituzione consentita' : `${row.replacements} sostituzioni consentite`}</span>{/if}
          </li>
        {/each}
      </ol>
    {:else if futureOnly}
      <p class="campaign-muted">Nessun privilegio futuro dichiarato.</p>
    {/if}
  {/snippet}
</EntryDetails>

<style>
  .progression-preview > li {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: .3rem .75rem;
  }
  .progression-preview strong { font-size: .92rem; }
  .progression-preview > li > :nth-child(n + 3) { grid-column: 1 / -1; }
  .progression-links { list-style: none; padding: 0; margin: 0; }
  .progression-links:empty { display: none; }
  .progression-links li { border: 0; padding-block: .2rem; }
  .progression-preview p { margin: 0; }
  summary { color: var(--gold); cursor: pointer; }
</style>
