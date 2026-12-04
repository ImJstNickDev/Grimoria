<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { api } from '../ui/api';
  import { deviceId, nextSerial } from './playback-device';
  import { commandWriter, message, narrativePath, read } from './api';
  import { observeClock } from './presentation-clock';
  import SequenceStage from './SequenceStage.svelte';
  import { currentPosition, deviceStates, timeLabel, type DeviceStatus, type Playback } from './timeline';
  import type { Publication } from './model';
  let {
    campaignId,
    publication,
    playback,
    controls,
    epoch,
    programRevision = 0,
    onUpdate,
    active = true,
  }: {
    campaignId: string;
    publication: Publication;
    playback: Playback;
    controls?: boolean;
    epoch: string;
    programRevision?: number;
    onUpdate?: () => void;
    active?: boolean;
  } = $props();
  const path = $derived('/program/' + publication.id + '/playback/' + playback.id);
  let offset = $state<number>(),
    now = $state(0),
    foreground = $state(true);
  let busy = $state(false),
    error = $state(''),
    subset = $state<string[]>([]),
    editing = $state(false);
  let slider = $state<number>();
  const position = $derived(offset === undefined ? playback.positionMs : currentPosition(playback, now + offset));
  const finished = $derived(position >= playback.durationMs && playback.status === 'playing');
  const running = $derived(
    active &&
      foreground &&
      offset !== undefined &&
      playback.status === 'playing' &&
      !finished &&
      now + offset >= (playback.anchorServerMs ?? Infinity),
  );
  const write = commandWriter();
  let previous = '',
    lastReport = -Infinity;
  let actualStatus: DeviceStatus = 'loading',
    actualPosition = 0;
  let devices = $state<
    { deviceId: string; accountId: string; revision: number; status: DeviceStatus; positionMs: number | null }[]
  >([]);
  function report(status: DeviceStatus, ms: number) {
    actualStatus = status;
    actualPosition = ms;
    if (controls) return;
    const time = performance.now();
    const effective = !active || !foreground ? 'suspended' : !offset ? 'loading' : finished ? 'ended' : status;
    const key = [playback.id, playback.revision, effective].join('/');
    if (time - lastReport < (key === previous ? 5000 : 250)) return;
    previous = key;
    lastReport = time;
    void api(narrativePath(campaignId) + path + '/device', {
      method: 'PUT',
      body: {
        deviceId,
        revision: playback.revision,
        serial: nextSerial(),
        status: effective,
        positionMs: Math.round(Math.max(0, Math.min(playback.durationMs, ms))),
      },
    }).catch(() => {});
  }
  onMount(() => {
    const clean = observeClock(campaignId, (value) => {
      now = performance.now();
      offset = value;
    });
    const visible = () => {
      foreground = !document.hidden;
      now = performance.now();
      report(actualStatus, actualPosition);
    };
    visible();
    let timer: ReturnType<typeof setTimeout>;
    function advance() {
      if (!document.hidden) {
        now = performance.now();
        report(actualStatus, actualPosition);
      }
      timer = setTimeout(advance, active && !document.hidden && playback.status === 'playing' ? 40 : 200);
    }
    advance();
    document.addEventListener('visibilitychange', visible);
    return () => {
      clearTimeout(timer);
      clean();
      document.removeEventListener('visibilitychange', visible);
    };
  });
  $effect(() => {
    const endpoint = path + '/devices',
      id = campaignId;
    void playback.revision;
    if (!controls) return;
    const ctl = new AbortController();
    let timeout: ReturnType<typeof setTimeout>;
    async function refresh() {
      try {
        const rows = await read<typeof devices>(id, endpoint, ctl.signal);
        if (!ctl.signal.aborted) devices = rows;
      } catch {
        if (!ctl.signal.aborted) devices = [];
      }
      if (!ctl.signal.aborted) timeout = setTimeout(refresh, 4000);
    }
    void refresh();
    return () => {
      ctl.abort();
      clearTimeout(timeout);
    };
  });
  async function command(action: 'play' | 'pause' | 'seek' | 'end', ms?: number) {
    if (busy) return;
    busy = true;
    error = '';
    try {
      await write(campaignId, path, 'PUT', epoch, {
        expectedProgramRevision: programRevision,
        expectedPlaybackRevision: playback.revision,
        action,
        ...(ms === undefined ? {} : { positionMs: Math.round(ms) }),
        ...(editing ? { accountIds: subset } : {}),
      });
    } catch (e) {
      error = message(e);
    } finally {
      busy = false;
      slider = undefined;
      onUpdate?.();
    }
  }
</script>

{#if publication.content.sequence}
  <SequenceStage
    {campaignId}
    segments={publication.content.sequence.segments}
    {position}
    {running}
    syncRevision={playback.revision}
    preparing={playback.status === 'preparing'}
    preloadOnly={!active}
    quiet={controls}
    onState={(s, p) => untrack(() => report(s, p))}
  />
{/if}
{#if controls}
  <div class="sequence-transport">
    <output>{timeLabel(position)} / {timeLabel(playback.durationMs)}</output>
    <input
      aria-label="Posizione in diretta"
      type="range"
      min="0"
      max={playback.durationMs}
      step="1"
      value={slider ?? position}
      oninput={(e) => (slider = +e.currentTarget.value)}
      onchange={(e) => command('seek', +e.currentTarget.value)}
      disabled={busy || (editing && !subset.length)}
    />
  </div>
  <div class="n-actions">
    <button
      disabled={busy || playback.status === 'ended' || (editing && !subset.length)}
      onclick={() => command(playback.status === 'playing' ? 'pause' : 'play')}
    >
      {playback.status === 'playing' ? 'Pausa' : playback.status === 'paused' ? 'Riprendi' : 'Avvia'}
    </button>
    <button disabled={busy || (editing && !subset.length)} onclick={() => command('end')}>Termina</button>
  </div>
  <details open>
    <summary>Destinatari e dispositivi</summary>
    <label class="n-check"><input type="checkbox" bind:checked={editing} />Controlla un sottoinsieme</label>
    {#each (publication.recipients ?? []).filter((r) => r.current && playback.accountIds?.includes(r.accountId)) as r}
      <div>
        {#if editing}<label class="n-check">
            <input type="checkbox" bind:group={subset} value={r.accountId} />{r.name}
          </label>{:else}<strong>{r.name}</strong>{/if}
        {#each devices.filter((d) => d.accountId === r.accountId) as d, i}
          <small>
            Dispositivo {i + 1} · {deviceStates[d.status]}
            {d.positionMs == null ? '' : timeLabel(d.positionMs)}
          </small>
        {:else}<small>In attesa del dispositivo</small>{/each}
      </div>
    {/each}
  </details>
  {#if error}<p role="alert">{error}</p>{/if}
{/if}
