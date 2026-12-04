<script lang="ts">
  import { getContext, setContext, untrack } from 'svelte';
  import { createNarrativeSession, narrativeSessionKey } from './drafts';
  import { message, read, updateReceipt } from './api';
  import { type DocumentView, type Revision, type Program, type Subtab, type Target } from './model';
  import type { CampaignPage } from '../campaigns/view';
  import HorizontalNavigation from '../ui/HorizontalNavigation.svelte';
  import Archive from './Archive.svelte';
  import Composer from './Composer.svelte';
  import LiveDocument from './LiveDocument.svelte';
  import Notices from './Notices.svelte';
  import Rolls from './Rolls.svelte';
  import Chat from './Chat.svelte';
  import './narrative.css';
  let {
    campaignId,
    isDm,
    accountId,
    revision,
    page,
    onNavigate,
  }: {
    campaignId: string;
    isDm: boolean;
    accountId: string;
    revision: number;
    page: CampaignPage | undefined;
    onNavigate: (page: CampaignPage) => Promise<void>;
  } = $props();
  let program = $state<Program>(),
    error = $state(''),
    local = $state(0),
    tab = $state<Subtab>('diretta'),
    composer = $state<Composer>(),
    targets = $state<Target[]>([]);
  let initialThreadId = $state<string>(),
    activated = $state(false),
    chatVisited = $state(false);
  const session =
    getContext<ReturnType<typeof createNarrativeSession> | undefined>(narrativeSessionKey) ??
    createNarrativeSession();
  setContext(narrativeSessionKey, session);
  let validatedScope = '';
  let displaying = $state(false);
  let historyOpen = $state(false);
  const tabs = $derived(
    isDm
      ? ([
          { id: 'diretta', label: 'Diretta' },
          { id: 'library', label: 'Libreria' },
          { id: 'chat', label: 'Chat' },
          { id: 'interactions', label: 'Interazioni' },
        ] as const)
      : ([
          { id: 'diretta', label: 'Diretta' },
          { id: 'inventory', label: 'Inventario' },
          { id: 'chat', label: 'Chat' },
        ] as const),
  );
  const visible = $derived(page === 'rtdungeon' || page === 'program');
  const playerVisible = $derived(visible && (page === 'program' || tab === 'diretta'));
  const currentRevision = $derived(revision + local);
  $effect(() => {
    const id = campaignId;
    void currentRevision;
    const ctl = new AbortController();
    read<Program>(id, '/program', ctl.signal)
      .then((result) => {
        if (ctl.signal.aborted) return;
        const scope = [id, isDm, accountId, result.membershipEpoch, result.activeCharacterId ?? ''].join('/');
        if (validatedScope !== scope) {
          const draft = session.select(scope);
          tab = draft.tab ?? 'diretta';
          targets = draft.composer?.targets ?? [];
          validatedScope = scope;
        }
        program = result;
        error = '';
        if (!isDm && result.current?.receipt && !result.current.receipt.deliveredAt) {
          void updateReceipt(id, result.current.id, { state: 'delivered' }).catch(() => {});
        }
      })
      .catch((e) => {
        if (!ctl.signal.aborted) {
          program = undefined;
          error = message(e);
        }
      });
    return () => ctl.abort();
  });
  $effect(() => {
    if (program) {
      const selected = tab;
      untrack(() => {
        session.active().tab = selected;
      });
    }
  });
  $effect(() => {
    if (visible) activated = true;
    if (page === 'rtdungeon' && tab === 'chat') chatVisited = true;
  });
  async function draft(doc: DocumentView, duplicate: boolean, prior?: Revision) {
    if (composer?.openDraft(doc, duplicate, prior)) tab = 'diretta';
  }
  async function chat(thread: string) {
    initialThreadId = thread;
    await onNavigate('rtdungeon');
    if (page !== 'rtdungeon') return false;
    tab = 'chat';
    return true;
  }
  function composeFor(account: string) {
    const target = program?.recipients?.find((p) => p.accountId === account);
    if (target) targets = [{ accountId: target.accountId, characterId: target.characterId }];
    tab = 'diretta';
  }
  function updated() {
    local++;
  }
</script>

{#if program}
  {#key [campaignId, isDm, accountId, program.membershipEpoch, program.activeCharacterId ?? ''].join('/')}
    <Notices
      bind:displaying
      {campaignId}
      {program}
      {isDm}
      revision={currentRevision}
      onChat={chat}
      onUpdate={updated}
    />
    {#if activated || (!isDm && program.current?.content.kind === 'sequence')}
      <section class="narrative n-workspace" hidden={!visible} aria-label="Spazio narrativo">
        {#if page === 'rtdungeon'}
          <HorizontalNavigation
            class="n-tabs"
            label="Sezioni RTDungeon"
            destinations={tabs}
            current={tab}
            controls="narrative-outlet"
            placement="top"
            onNavigate={(next) => (tab = next)}
          />
        {/if}
        <div id="narrative-outlet">
          {#if isDm}
            <div hidden={page !== 'rtdungeon' || tab !== 'diretta'} data-narrative-form>
              <Composer
                active={page === 'rtdungeon' && tab === 'diretta'}
                bind:this={composer}
                {campaignId}
                {program}
                revision={currentRevision}
                onUpdate={updated}
                bind:targets
              />
            </div>
          {:else if !displaying && (playerVisible || program.current?.content.kind === 'sequence')}
            <div hidden={!playerVisible}>
              <LiveDocument
                {campaignId}
                epoch={program.membershipEpoch}
                publication={program.current}
                active={playerVisible}
                revision={currentRevision}
              />
              {#if playerVisible}<Rolls
                  {campaignId}
                  epoch={program.membershipEpoch}
                  {isDm}
                  revision={currentRevision}
                  onUpdate={updated}
                />{/if}
            </div>
          {/if}
          {#if page === 'rtdungeon' && (tab === 'inventory' || tab === 'library')}
            <Archive {campaignId} {isDm} {program} revision={currentRevision} onDraft={draft} onUpdate={updated} />
            {#if !isDm}<details class="n-tools n-roll-history" bind:open={historyOpen}>
                <summary>Tiri comunicati</summary>
                {#if historyOpen}<Rolls
                    {campaignId}
                    epoch={program.membershipEpoch}
                    {isDm}
                    answered
                    revision={currentRevision}
                    onUpdate={updated}
                  />{/if}
              </details>{/if}
          {:else if page === 'rtdungeon' && tab === 'interactions' && isDm}
            <Rolls
              {campaignId}
              epoch={program.membershipEpoch}
              people={program.recipients}
              {isDm}
              revision={currentRevision}
              onUpdate={updated}
            />
          {/if}
          {#if chatVisited}
            <div hidden={page !== 'rtdungeon' || tab !== 'chat'}>
              <Chat
                {campaignId}
                {isDm}
                {accountId}
                epoch={program.membershipEpoch}
                revision={currentRevision}
                {initialThreadId}
                active={page === 'rtdungeon' && tab === 'chat'}
                onCompose={composeFor}
              />
            </div>
          {/if}
        </div>
      </section>
    {/if}
  {/key}
{:else if visible}
  {#if error}<p class="campaign-problem" role="alert">{error}</p>
    <button type="button" onclick={updated}>Riprova</button>{:else}<p role="status">
      Apertura dello spazio narrativo…
    </p>{/if}
{/if}
