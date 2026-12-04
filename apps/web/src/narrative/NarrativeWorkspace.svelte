<script lang="ts">
  import { getContext, onDestroy, setContext, tick, untrack } from 'svelte';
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
  import type ExperienceEditor from './engine/ExperienceEditor.svelte';
  import EngineLive from './engine/EngineLive.svelte';
  import RunMonitor from './engine/RunMonitor.svelte';
  import { playerView, type RunPage } from './engine/engine-api';
  import { mergeRunPages } from './engine/run-pages';
  import { ApiError } from '../ui/api';
  import './narrative.css';
  import './engine/engine.css';
  let {
    campaignId,
    isDm,
    accountId,
    revision,
    page,
    onNavigate,
    displaying = $bindable(false),
  }: {
    campaignId: string;
    isDm: boolean;
    accountId: string;
    revision: number;
    page: CampaignPage | undefined;
    onNavigate: (page: CampaignPage) => Promise<void>;
    displaying?: boolean;
  } = $props();
  let program = $state<Program>(),
    error = $state(''),
    local = $state(0),
    tab = $state<Subtab>('diretta'),
    composer = $state<Composer>(),
    targets = $state<Target[]>([]);
  let editor = $state<ExperienceEditor>(), Editor = $state<typeof ExperienceEditor>();
  let editorOpen = $state(false), editorError = $state(''), runError = $state(''), monitorFocus = $state('');
  let runScope = $state(''), recentRuns = $state<RunPage>({ items: [] }), historyRuns = $state<RunPage>();
  let historyBusy = $state(false), historyError = $state('');
  let historyRequest: AbortController | undefined;
  onDestroy(() => historyRequest?.abort());
  let initialThreadId = $state<string>(),
    activated = $state(false),
    chatVisited = $state(false);
  const session =
    getContext<ReturnType<typeof createNarrativeSession> | undefined>(narrativeSessionKey) ??
    createNarrativeSession();
  setContext(narrativeSessionKey, session);
  let validatedScope = '';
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
  const authorizedEngineScope = $derived(program ? [campaignId, isDm, accountId, program.membershipEpoch, program.activeCharacterId].join('/') : '');
  const runs = $derived(runScope === authorizedEngineScope ? mergeRunPages(recentRuns.items, historyRuns?.items ?? []) : []);
  const runCursor = $derived(runScope === authorizedEngineScope && isDm ? (historyRuns ? historyRuns.nextCursor : recentRuns.nextCursor) : undefined);
  const visible = $derived(page === 'rtdungeon' || page === 'program');
  const revealedPublication = $derived(program?.current?.receipt?.revealedAt ? program.current.id : undefined);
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
          editorOpen = false;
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
  $effect(() => {
    const id = campaignId;
    const scope = authorizedEngineScope;
    if (scope !== untrack(() => runScope)) {
      resetRunHistory();
      recentRuns = { items: [] };
      runError = '';
      monitorFocus = '';
      runScope = scope;
    }
    if (!scope) return;
    void currentRevision;
    const ctl = new AbortController();
    read<RunPage>(id, isDm ? '/engine/runs?limit=64' : '/engine/runs', ctl.signal)
      .then((result) => {
        if (ctl.signal.aborted) return;
        if (!isDm) {
          const active = new Set(result.items.flatMap((run) => {
            const id = playerView(run).interaction?.activationId;
            return id ? [run.id + '//' + id] : [];
          }));
          const buffer = session.active().engineAnswers;
          for (const key of buffer.keys()) if (!active.has(key)) buffer.delete(key);
        }
        if (historyRuns) {
          const first = new Set(result.items.map((run) => run.id));
          const displaced = recentRuns.items.filter((run) => !first.has(run.id));
          historyRuns = { ...historyRuns, items: mergeRunPages(displaced, historyRuns.items) };
        }
        recentRuns = result;
        runError = '';
      })
      .catch((failure) => {
        if (ctl.signal.aborted) return;
        if (!isDm || (failure instanceof ApiError && [401, 403, 404].includes(failure.status))) {
          resetRunHistory();
          recentRuns = { items: [] };
        }
        runError = message(failure);
      });
    return () => ctl.abort();
  });
  function resetRunHistory() {
    historyRequest?.abort();
    historyRequest = undefined;
    historyRuns = undefined;
    historyBusy = false;
    historyError = '';
  }
  async function loadEarlierRuns() {
    const cursor = runCursor;
    const scope = authorizedEngineScope;
    if (!cursor || !scope || historyBusy) return;
    const previous = recentRuns.items;
    const ctl = new AbortController();
    historyRequest = ctl;
    historyBusy = true;
    historyError = '';
    try {
      const query = new URLSearchParams({ before: cursor, limit: '64' });
      const result = await read<RunPage>(campaignId, '/engine/runs?' + query, ctl.signal);
      if (ctl.signal.aborted || scope !== authorizedEngineScope) return;
      const recent = new Set(recentRuns.items.map((run) => run.id));
      const displaced = previous.filter((run) => !recent.has(run.id));
      historyRuns = { ...result, items: mergeRunPages(displaced, historyRuns?.items ?? [], result.items) };
    } catch (failure) {
      if (!ctl.signal.aborted && scope === authorizedEngineScope) historyError = message(failure);
    } finally {
      if (historyRequest === ctl) {
        historyRequest = undefined;
        historyBusy = false;
      }
    }
  }
  async function openExperience(fresh = false, doc?: DocumentView, duplicate = false, prior?: Revision) {
    const scope = validatedScope;
    editorError = '';
    try {
      Editor ??= (await import('./engine/ExperienceEditor.svelte')).default;
      await tick();
      if (scope !== validatedScope || !isDm) return;
      if (fresh ? editor?.newDraft() : editor?.openDraft(doc, duplicate, prior)) { editorOpen = true; tab = 'library'; }
    } catch (failure) { editorError = message(failure); }
  }
  async function draft(doc: DocumentView, duplicate: boolean, prior?: Revision) {
    if ((prior?.content ?? doc.content).kind === 'experience') await openExperience(false, doc, duplicate, prior);
    else if (composer?.openDraft(doc, duplicate, prior)) tab = 'diretta';
  }
  function startExperience(id: string) {
    monitorFocus = id;
    tab = 'diretta';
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
      {runs}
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
              {#if page === 'rtdungeon' && tab === 'diretta'}<RunMonitor {campaignId} epoch={program.membershipEpoch} {runs} onUpdate={updated} focusId={monitorFocus} onEarlier={runCursor ? loadEarlierRuns : undefined} earlierBusy={historyBusy} earlierError={historyError} />{/if}
              {#if runError && page === 'rtdungeon' && tab === 'diretta'}<p class="campaign-problem" role="alert">{runError}</p>{/if}
              <Composer
                active={page === 'rtdungeon' && tab === 'diretta'}
                bind:this={composer}
                {campaignId}
                {program}
                revision={currentRevision}
                onUpdate={updated}
                onExperience={() => openExperience()}
                bind:targets
              />
            </div>
            <div hidden={page !== 'rtdungeon' || tab !== 'library' || !editorOpen} data-narrative-form>
              {#if Editor}<Editor bind:this={editor} {campaignId} {program} {runs} active={page === 'rtdungeon' && tab === 'library' && editorOpen} onBack={() => editorOpen = false} onUpdate={updated} onStart={startExperience} />{/if}
            </div>
          {:else if !displaying && (playerVisible || program.current?.content.kind === 'sequence')}
            <div hidden={!playerVisible}>
              {#if (program.current || !runs.some((run) => playerView(run).interaction)) && !revealedPublication}<LiveDocument
                {campaignId}
                epoch={program.membershipEpoch}
                publication={program.current}
                active={playerVisible}
                revision={currentRevision}
              />{/if}
              {#if playerVisible}<EngineLive {campaignId} epoch={program.membershipEpoch} {runs} currentPublication={revealedPublication} onUpdate={updated} />{/if}
              {#if playerVisible}<Rolls
                  {campaignId}
                  epoch={program.membershipEpoch}
                  {isDm}
                  hideEmpty={runs.some((run) => playerView(run).interaction?.type === 'prompt' || playerView(run).interaction?.type === 'reveal')}
                  revision={currentRevision}
                  onUpdate={updated}
                />{/if}
            </div>
          {/if}
          {#if page === 'rtdungeon' && isDm && tab === 'library' && editorError}<p class="campaign-problem" role="alert">{editorError}</p>{/if}
          {#if page === 'rtdungeon' && (tab === 'inventory' || (tab === 'library' && !editorOpen))}
            <Archive {campaignId} {isDm} {program} revision={currentRevision} onDraft={draft} onUpdate={updated} onExperience={() => openExperience()} onNewExperience={() => openExperience(true)} />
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
