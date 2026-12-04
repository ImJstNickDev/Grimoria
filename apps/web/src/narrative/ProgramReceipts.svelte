<script lang="ts">
  import LiveSequence from './LiveSequence.svelte';
  import { campaignDate } from '../campaigns/api';
  import { commandWriter, message } from './api';
  import { type Publication, type Target } from './model';
  let {
    campaignId,
    epoch,
    programRevision,
    publication,
    administration = false,
    onUpdate,
  }: {
    campaignId: string;
    epoch: string;
    programRevision: number;
    publication: Publication;
    administration?: boolean;
    onUpdate: () => void;
  } = $props();
  let busy = $state(false),
    error = $state('');
  const write = commandWriter();
  async function change(action: 'end' | 'hide' | 'show' | 'revoke', recipients: Target[]) {
    busy = true;
    error = '';
    try {
      await write(campaignId, '/program/' + publication.id, 'PUT', epoch, {
        expectedProgramRevision: programRevision,
        action,
        recipients: recipients.map(({ accountId, characterId }) => ({ accountId, characterId })),
      });
      onUpdate();
    } catch (e) {
      error = message(e);
      onUpdate();
    } finally {
      busy = false;
    }
  }
</script>

<section class="n-deliveries" aria-label={'Ricevute di ' + publication.content.title}>
  <h4>{publication.content.title}</h4>
  <time class="n-meta" datetime={publication.createdAt}>
    {campaignDate.format(new Date(publication.createdAt))}
  </time>
  {#if !administration}{#each publication.playbacks ?? [] as playback (playback.id)}
      <LiveSequence {campaignId} {epoch} {publication} {playback} {programRevision} {onUpdate} controls />
    {/each}{/if}
  <ul class="n-list">
    {#each (publication.recipients ?? []).filter((r) => administration || r.current) as person}
      <li>
        <div>
          <strong>{person.name}</strong><small>
            {person.revoked
              ? 'Revocato'
              : person.hidden
                ? 'Nascosto'
                : person.receipt.revealedAt
                  ? 'Rivelato'
                  : person.receipt.readAt
                    ? 'Letto'
                    : person.receipt.deliveredAt
                      ? 'Consegnato'
                      : 'Inviato'}
          </small>
        </div>
        <div class="n-actions">
          {#if person.current}<button type="button" disabled={busy} onclick={() => change('end', [person])}>
              Termina diretta
            </button>{/if}
          {#if administration && !person.revoked}
            <button type="button" disabled={busy} onclick={() => change(person.hidden ? 'show' : 'hide', [person])}>
              {person.hidden ? 'Mostra' : 'Nascondi'}
            </button>
            <button
              type="button"
              disabled={busy}
              onclick={() => {
                if (window.confirm('Revocare questo contenuto per ' + person.name + '?'))
                  void change('revoke', [person]);
              }}
            >
              Revoca
            </button>
          {/if}
        </div>
      </li>
    {/each}
  </ul>
  {#if error}<p class="campaign-problem" role="alert">{error}</p>{/if}
</section>
