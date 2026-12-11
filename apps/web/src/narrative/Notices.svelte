<script lang="ts">
  import { api, ApiError } from '../ui/api';
  import { getNarrativeDrafts } from './drafts';
  import { restoreReturnPoint } from './return-point';
  import Icon from '../ui/Icon.svelte';
  import { campaignDate } from '../campaigns/api';
  import { read, message, narrativePath, updateReceipt } from './api';
  import { forcedNotice, noticeModes, type Notice, type Program, type Publication } from './model';
  import type { Roll } from './rolls';
  import NoticeDialog from './NoticeDialog.svelte';
  import DocumentReader from './DocumentReader.svelte';
  import LiveDocument from './LiveDocument.svelte';
  import Rolls from './Rolls.svelte';
  import RollResponse from './RollResponse.svelte';
  import OfferNotice from '../game/inventory/OfferNotice.svelte';
  import DungeonMasterCastNotice from '../game/magic/DungeonMasterCastNotice.svelte';
  import SpellReactionPrompt from '../game/magic/SpellReactionPrompt.svelte';
  import DamageReactionPrompt from '../game/runtime/DamageReactionPrompt.svelte';
  import EnginePlayer from './engine/EnginePlayer.svelte';
  import { playerView, type Run } from './engine/engine-api';
  let {
    campaignId,
    program,
    runs = [],
    isDm,
    displaying = $bindable(false),
    revision,
    onChat,
    onUpdate,
  }: {
    campaignId: string;
    program: Program;
    runs?: Run[];
    isDm: boolean;
    displaying?: boolean;
    revision: number;
    onChat: (accountId: string) => Promise<boolean>;
    onUpdate: () => void;
  } = $props();
  let items = $state<Notice[]>([]),
    unread = $state(0),
    expanded = $state(false),
    manual = $state<Notice>(),
    local = $state(0),
    busy = $state(false);
  let roll = $state<Roll>(),
    publication = $state<Publication>(),
    error = $state(''),
    detailError = $state('');
  let offset = $state(0),
    total = $state(0),
    pageItems = $state<Notice[]>([]);
  let loadedTarget = '';
  const forced = $derived(
    forcedNotice(
      items.filter(
        (n) =>
          n.mode !== 'cinematic' ||
          (program.current?.id === n.targetId && program.current.playbacks?.some((p) => p.status !== 'ended')),
      ),
    ),
  );
  const currentCinema = $derived(
    !isDm &&
      program.current?.notice.mode === 'cinematic' &&
      program.current.playbacks?.some((p) => p.status !== 'ended'),
  );
  const shown = $derived(currentCinema ? undefined : (forced ?? manual));
  const experience = $derived(shown?.kind === 'experience' ? runs.find((run) => run.id === shown?.targetId) : undefined);
  const experienceView = $derived(experience ? playerView(experience) : undefined);
  const immersive = $derived(shown?.mode === 'forced_live' || shown?.mode === 'cinematic');
  $effect(() => {
    displaying = !!currentCinema || !!shown;
    if (currentCinema) {
      manual = undefined;
      expanded = false;
    }
  });
  const drafts = getNarrativeDrafts();
  let validated = $state(false);
  $effect(() => {
    const visible = shown;
    if (currentCinema || visible || !validated || !drafts.returnPoint) return;
    const point = drafts.returnPoint;
    drafts.returnPoint = undefined;
    const ctl = new AbortController();
    restoreReturnPoint(point, ctl.signal);
    return () => ctl.abort();
  });
  const labels: Record<Notice['kind'], string> = {
    inventoryOffer: 'Offerta di trasferimento', roll: 'Richiesta di tiro', publication: 'Contenuto narrativo',
    chat: 'Messaggio privato', experience: 'Interazione narrativa', magicCast: 'Lancio di un incantesimo',
    spellReaction: 'Opportunità di reazione', damageReaction: 'Reazione prima del danno',
  };
  const delivered = new Set<string>();
  let faded = $state<string[]>([]);
  const recent = $derived(
    items.find(
      (n) => !n.deferred && !n.opened && n.mode !== 'silent' && !(n.mode === 'normal' && faded.includes(n.id)),
    ),
  );
  $effect(() => {
    const n = recent;
    if (!n || n.mode !== 'normal' || !n.dismissible || expanded || forced) return;
    const timer = setTimeout(() => (faded = [...faded, n.id]), 7000);
    return () => clearTimeout(timer);
  });
  const path = $derived(narrativePath(campaignId) + '/notices/');
  const act = (id: string, action: string) =>
    api<void>(path + encodeURIComponent(id), { method: 'PUT', body: { action } });
  $effect(() => {
    void revision;
    void local;
    const ctl = new AbortController();
    read<{ items: Notice[]; unread: number; total: number }>(campaignId, '/notices', ctl.signal)
      .then((result) => {
        if (ctl.signal.aborted) return;
        validated = true;
        items = result.items;
        unread = result.unread;
        total = result.total;
        error = '';
        const ids = result.items.filter((n) => !n.delivered && !delivered.has(n.id)).map((n) => n.id);
        if (ids.length) {
          ids.forEach((id) => delivered.add(id));
          void api(path + 'delivered', { method: 'PUT', body: { ids } }).catch(() =>
            ids.forEach((id) => delivered.delete(id)),
          );
        }
        // Keep only the identifiers relevant to the current inbox.
        const visible = new Set(result.items.map((n) => n.id));
        for (const id of delivered) if (!visible.has(id)) delivered.delete(id);
        faded = faded.filter((id) => visible.has(id));
      })
      .catch((e) => {
        if (!ctl.signal.aborted) {
          items = [];
          manual = undefined;
          unread = 0;
          error = message(e);
        }
      });
    return () => ctl.abort();
  });
  $effect(() => {
    const start = offset;
    void revision;
    void local;
    pageItems = [];
    if (!expanded || !start) return;
    const ctl = new AbortController();
    read<{ items: Notice[] }>(campaignId, '/notices?offset=' + start, ctl.signal)
      .then((result) => {
        if (ctl.signal.aborted) return;
        if (!result.items.length) {
          offset = 0;
          return;
        }
        pageItems = result.items;
        const ids = result.items.filter((n) => !n.delivered).map((n) => n.id);
        if (ids.length)
          void api(path + 'delivered', { method: 'PUT', body: { ids } }).catch((e) => {
            if (!ctl.signal.aborted) error = message(e);
          });
      })
      .catch((e) => {
        if (!ctl.signal.aborted) error = message(e);
      });
    return () => ctl.abort();
  });
  $effect(() => {
    const notice = shown,
      id = campaignId;
    void revision;
    if (loadedTarget !== notice?.targetId) {
      roll = undefined;
      publication = undefined;
      loadedTarget = notice?.targetId ?? '';
    }
    detailError = '';
    if (!notice) return;
    const ctl = new AbortController();
    const task =
      notice.kind === 'roll'
        ? read<Roll>(id, '/rolls/' + notice.targetId, ctl.signal).then((v) => {
            if (!ctl.signal.aborted) roll = v;
          })
        : notice.kind === 'publication'
          ? read<Publication>(id, '/inventory/' + notice.targetId, ctl.signal).then((v) => {
              if (!ctl.signal.aborted) publication = v;
            })
          : undefined;
    void task?.catch((e) => {
      if (!ctl.signal.aborted) {
        roll = undefined;
        publication = undefined;
        if (manual?.id === notice.id && e instanceof ApiError && [403, 404].includes(e.status)) {
          manual = undefined;
          local++;
        } else detailError = message(e);
      }
    });
    return () => ctl.abort();
  });
  $effect(() => {
    const due = roll?.deadline;
    if (!due) return;
    const remaining = new Date(due).getTime() - Date.now();
    const timer = setTimeout(
      () => {
        manual = undefined;
        local++;
        onUpdate();
      },
      Math.min(2147483647, Math.max(100, remaining + 50)),
    );
    return () => clearTimeout(timer);
  });
  async function action(notice: Notice, what: 'open' | 'dismiss' | 'defer') {
    if (busy) return;
    busy = true;
    error = '';
    try {
      if (what === 'open' && notice.kind === 'chat') {
        if (!(await onChat(notice.targetId))) return;
        expanded = false;
      }
      if (what === 'open' && notice.kind === 'publication')
        await updateReceipt(campaignId, notice.targetId, { state: 'read' });
      await act(notice.id, what);
      if (manual?.id === notice.id) manual = undefined;
      local++;
    } catch (e) {
      error = message(e);
    } finally {
      busy = false;
    }
  }
  function resolved() {
    manual = undefined;
    local += 1;
    onUpdate();
  }

  function open(notice: Notice) {
    if (notice.kind === 'chat') void action(notice, 'open');
    else {
      manual = notice;
      expanded = false;
    }
  }
</script>

{#if total || expanded || error}
  <section class="n-notices narrative" aria-label="Notifiche narrative">
    <button class="n-notice-toggle" type="button" aria-expanded={expanded} onclick={() => (expanded = !expanded)}>
      <Icon name="radio" />Notifiche narrative <strong>{unread}</strong>
    </button>
    {#if !expanded && !forced}
      {#if recent}<button
          type="button"
          class="n-link"
          class:n-important={recent.mode === 'important'}
          onclick={() => open(recent!)}
        >
          {#if recent.mode === 'important'}Importante ·
          {/if}{labels[recent.kind]} · {recent.mode === 'interactive' && ['roll', 'spellReaction', 'damageReaction'].includes(recent.kind)
            ? 'Rispondi'
            : 'Apri'}
        </button>{/if}
    {/if}
    {#if expanded}<ul class="n-list">
        {#each offset ? pageItems : items as n (n.id)}<li>
            <button type="button" class="n-link" onclick={() => open(n)}>
              {labels[n.kind]} · {noticeModes[n.mode]}{n.deferred ? ' · Rimandata' : ''}
            </button><small>{campaignDate.format(new Date(n.createdAt))}</small>
            {#if n.dismissible}<button type="button" disabled={busy} onclick={() => action(n, 'dismiss')}>
                Chiudi
              </button>{/if}
            {#if n.deferrable && !n.deferred}<button
                type="button"
                disabled={busy}
                onclick={() => action(n, 'defer')}
              >
                Rimanda
              </button>{/if}
          </li>{:else}<li>Nessuna notifica.</li>{/each}
      </ul>
      {#if total > 80 || offset}
        <nav class="n-actions" aria-label="Pagine delle notifiche">
          <button type="button" disabled={!offset} onclick={() => (offset = Math.max(0, offset - 80))}>
            Precedenti
          </button>
          <button type="button" disabled={offset + 80 >= total} onclick={() => (offset += 80)}>Successive</button>
        </nav>
      {/if}
    {/if}
    {#if error}<p class="campaign-problem" role="alert">{error}</p>{/if}
  </section>
{/if}
{#if currentCinema || shown}
  <NoticeDialog
    full={!!currentCinema || immersive}
    title={currentCinema || immersive || !shown ? 'Live' : labels[shown.kind]}
    onEscape={() => {
      if (shown?.dismissible) void action(shown, 'dismiss');
    }}
  >
    {#if currentCinema && program.current}
      <LiveDocument {campaignId} epoch={program.membershipEpoch} publication={program.current} {revision} />
    {:else if shown}
      {#if shown.mode === 'forced_live' && shown.kind === 'roll'}
        <LiveDocument {campaignId} epoch={program.membershipEpoch} publication={program.current} {revision} />
      {/if}
      {#if roll}
        <RollResponse
          {campaignId}
          epoch={program.membershipEpoch}
          {roll}
          {isDm}
          onUpdate={() => {
            manual = undefined;
            local++;
            onUpdate();
          }}
        />
      {:else if shown.kind === 'inventoryOffer' && program.activeCharacterId}
        <OfferNotice {campaignId} characterId={program.activeCharacterId} offerId={shown.targetId} {revision} onDone={()=>{manual=undefined;local++;onUpdate();}} />
      {:else if shown.kind === 'magicCast' && isDm}
        <DungeonMasterCastNotice {campaignId} castId={shown.targetId} {revision} />
      {:else if shown.kind === 'spellReaction' && program.activeCharacterId}
        <SpellReactionPrompt {campaignId} characterId={program.activeCharacterId} reactionId={shown.targetId}
          {revision} onDone={resolved} />
      {:else if shown.kind === 'damageReaction' && program.activeCharacterId}
        <DamageReactionPrompt target={{campaignId, characterId:program.activeCharacterId}}
          membershipEpoch={program.membershipEpoch} reactionId={shown.targetId} {revision}
          canCancel={isDm} embedded onchange={resolved} />
      {:else if shown.kind === 'experience'}
        {#if experience && experienceView}
          <EnginePlayer {campaignId} epoch={program.membershipEpoch} run={experience} view={experienceView} {onUpdate} onSuccess={() => { if (shown) void action(shown, 'open'); }} standalone />
          {#if !experienceView.interaction}<p class="n-empty">Questa interazione non richiede una risposta.</p>{/if}
        {:else}<p class="n-empty">L’interazione non è più disponibile.</p>{/if}
      {:else if immersive && program.current?.id === shown.targetId}
        <LiveDocument {campaignId} epoch={program.membershipEpoch} publication={program.current} {revision} />
      {:else if publication && publication.content.kind === 'sequence'}
        <DocumentReader {campaignId} content={publication.content} {revision} />
      {:else if publication}
        <LiveDocument
          {campaignId}
          epoch={program.membershipEpoch}
          {publication}
          {revision}
          acknowledge={shown.mode === 'forced_live'}
        />
      {:else if detailError}<p class="campaign-problem" role="alert">{detailError}</p>
      {:else if shown.kind !== 'chat'}<p role="status">Apertura in corso…</p>{/if}
      {#if shown.mode === 'forced_live' && shown.kind === 'publication' && !isDm}
        <Rolls {campaignId} epoch={program.membershipEpoch} {isDm} {revision} {onUpdate} />
      {/if}
      <div class="n-actions n-submit">
        {#if shown.kind === 'publication' && !immersive}<button
            class="n-primary"
            type="button"
            disabled={busy}
            onclick={() => action(shown!, 'open')}
          >
            Conferma lettura
          </button>{/if}
        {#if shown.kind === 'experience' && !experienceView?.interaction}<button type="button" class="n-primary" disabled={busy} onclick={() => action(shown!, 'open')}>Torna alla pagina</button>{/if}
        {#if shown.dismissible}<button type="button" disabled={busy} onclick={() => action(shown!, 'dismiss')}>
            Chiudi
          </button>{/if}
        {#if shown.deferrable}<button type="button" disabled={busy} onclick={() => action(shown!, 'defer')}>
            Rimanda
          </button>{/if}
        {#if !forced && !shown.dismissible && !shown.deferrable && shown.kind === 'roll'}<button
            type="button"
            onclick={() => (manual = undefined)}
          >
            Torna alla pagina
          </button>{/if}
      </div>
      {#if error}<p class="campaign-problem" role="alert">{error}</p>{/if}
    {/if}
  </NoticeDialog>
{/if}
