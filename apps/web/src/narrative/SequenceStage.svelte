<script lang="ts">
  import { untrack } from 'svelte';
  import { campaignPath } from '../campaigns/api';
  import { correction, deviceStates, locate, type DeviceStatus, type Segment } from './timeline';
  let {
    campaignId,
    segments,
    position,
    running,
    preparing = false,
    preloadOnly = false,
    syncRevision = 0,
    quiet = false,
    onState,
  }: {
    campaignId: string;
    segments: Segment[];
    position: number;
    running: boolean;
    preparing?: boolean;
    preloadOnly?: boolean;
    syncRevision?: number;
    quiet?: boolean;
    onState?: (status: DeviceStatus, position: number) => void;
  } = $props();
  const here = $derived(locate(segments, position));
  const segment = $derived(segments[here.index]);
  const next = $derived(segments[here.index + 1]);
  const nextUrl = $derived(
    running &&
      !preloadOnly &&
      segment &&
      segment.durationMs - here.elapsed <= 2000 &&
      next?.assetId &&
      next.assetId !== segment.assetId
      ? '/api/v1' + campaignPath(campaignId) + '/assets/' + next.assetId + '/content'
      : undefined,
  );
  const progress = $derived(segment ? here.elapsed / Math.max(1, segment.durationMs) : 0);
  const url = $derived(
    segment?.assetId && '/api/v1' + campaignPath(campaignId) + '/assets/' + segment.assetId + '/content',
  );
  let video = $state<HTMLVideoElement>();
  let status = $state<DeviceStatus>('loading');
  let reduced = $state(false),
    retry = $state(0);
  let presented: number | undefined;
  let attempt = 0,
    pending = false,
    lastCorrection = 0,
    forceSeek = true;
  let bufferingSince = 0,
    lastRecovery = -Infinity;
  const blocked = $derived(status === 'audio_blocked' || status === 'autoplay_blocked');
  const failed = $derived(status === 'unsupported' || status === 'unavailable');
  const target = () => ((segment?.startMs ?? 0) + here.elapsed) / 1000;
  function align(force = false) {
    if (!video || video.readyState < 1 || video.seeking) return;
    const delta = 1000 * (target() - video.currentTime);
    const adjustment = correction(delta);
    if ((force && Math.abs(delta) > 45) || adjustment.seek) {
      video.currentTime = Math.max(0, Math.min(video.duration, target()));
      video.playbackRate = 1;
    } else video.playbackRate = running ? adjustment.rate : 1;
    forceSeek = false;
  }
  async function play(gesture = false) {
    const node = video;
    if (!node || pending || !running || (!gesture && (blocked || failed)) || document.hidden) return;
    const token = ++attempt;
    pending = true;
    try {
      align(gesture || forceSeek);
      await node.play();
    } catch (e) {
      if (node === video && token === attempt && running) {
        const name = e instanceof DOMException ? e.name : '';
        if (name === 'NotAllowedError') status = node.muted ? 'autoplay_blocked' : 'audio_blocked';
        else if (name !== 'AbortError') status = name === 'NotSupportedError' ? 'unsupported' : 'unavailable';
      }
    } finally {
      if (token === attempt) pending = false;
    }
  }
  function recover() {
    if (!url) return;
    status = 'loading';
    if (video) {
      forceSeek = true;
      video.load();
    } else retry++;
  }
  function waiting() {
    if (!running || blocked || failed || status === 'buffering') return;
    bufferingSince = performance.now();
    status = 'buffering';
  }
  function canPlay() {
    if (!running || status !== 'buffering') return;
    const now = performance.now();
    if (now - bufferingSince >= 400 && now - lastRecovery >= 1200) {
      lastRecovery = now;
      align(true);
    }
    void play();
  }
  function loaded() {
    align(true);
    status = 'ready';
    if (running) void play();
  }
  function watchVideo(node: HTMLVideoElement) {
    let frame = 0,
      alive = true;
    function observe(_: number, meta: VideoFrameCallbackMetadata) {
      if (!alive) return;
      presented = meta.mediaTime;
      frame = node.requestVideoFrameCallback(observe);
    }
    presented = undefined;
    if (node.requestVideoFrameCallback) frame = node.requestVideoFrameCallback(observe);
    return {
      destroy() {
        alive = false;
        if (frame) node.cancelVideoFrameCallback(frame);
        node.pause();
        node.removeAttribute('src');
        node.load();
      },
    };
  }
  $effect(() => {
    const key = segment?.id;
    const source = url;
    untrack(() => {
      void key;
      void source;
      attempt++;
      pending = false;
      forceSeek = true;
      lastCorrection = 0;
      lastRecovery = -Infinity;
      presented = undefined;
      status = source
        ? 'loading'
        : segment?.type === 'image' || segment?.type === 'video'
          ? 'unavailable'
          : 'ready';
    });
  });
  $effect(() => {
    void syncRevision;
    untrack(() => {
      forceSeek = true;
      align(true);
    });
  });
  $effect(() => {
    const node = video,
      active = running;
    if (!node) return;
    if (!active) {
      attempt++;
      pending = false;
      node.pause();
      node.playbackRate = 1;
    } else
      untrack(() => {
        if (node.readyState >= 2) void play();
      });
  });
  $effect(() => {
    void position;
    if (!video || preloadOnly) return;
    untrack(() => {
      const now = performance.now();
      // A stalled decoder needs its current request to finish. Catch up once
      // it can play again, with a cooldown if the recovery seek also stalls.
      if (running && status === 'buffering') return;
      if (!running || now - lastCorrection >= 750) {
        align(forceSeek || !running);
        lastCorrection = now;
      }
    });
  });
  $effect(() => {
    void position;
    let actual = position;
    if (video && segment)
      actual =
        position - here.elapsed + Math.max(0, (presented ?? video.currentTime) * 1000 - (segment.startMs ?? 0));
    const state =
      status === 'ready' || status === 'playing'
        ? preparing
          ? 'ready'
          : running && (!video || status === 'playing')
            ? 'playing'
            : running
              ? 'ready'
              : 'paused'
        : status;
    onState?.(state, Math.round(actual));
  });
  $effect(() => {
    const query = matchMedia('(prefers-reduced-motion: reduce)');
    const change = () => (reduced = query.matches);
    const resume = () => {
      forceSeek = true;
      if (!document.hidden && running) {
        align(true);
        void play();
      }
    };
    const online = () => {
      if (status === 'unavailable') recover();
      else resume();
    };
    window.addEventListener('online', online);
    change();
    query.addEventListener('change', change);
    document.addEventListener('visibilitychange', resume);
    return () => {
      window.removeEventListener('online', online);
      query.removeEventListener('change', change);
      document.removeEventListener('visibilitychange', resume);
    };
  });
</script>

<div class="sequence-stage" aria-label="Presentazione" data-segment={segment?.id}>
  {#if segment}
    {#key segment.id + (url ?? '') + retry}
      <div
        class="sequence-frame"
        style:opacity={!reduced && segment.effect === 'fade' ? Math.min(1, progress * 8, (1 - progress) * 8) : 1}
        style:transform={!reduced && segment.effect === 'zoom' ? 'scale(' + (1 + 0.12 * progress) + ')' : undefined}
      >
        {#if url && segment.type === 'video'}
          <!-- svelte-ignore a11y_media_has_caption -->
          <video
            bind:this={video}
            use:watchVideo
            src={url}
            playsinline
            preload={preloadOnly ? 'metadata' : 'auto'}
            muted={quiet || segment.muted === true}
            style:object-fit={segment.fit ?? 'contain'}
            onloadeddata={loaded}
            onplaying={() => {
              status = 'playing';
            }}
            onwaiting={waiting}
            oncanplay={canPlay}
            onerror={() => {
              if (video?.getAttribute('src')) status = video.error?.code === 4 ? 'unsupported' : 'unavailable';
            }}
          ></video>
        {:else if url}
          <img
            src={url}
            alt={segment.text ?? ''}
            style:object-fit={segment.fit ?? 'contain'}
            onload={() => (status = 'ready')}
            onerror={() => (status = 'unavailable')}
          />
        {/if}
        {#if segment.text}<p class:caption={!!url}>
            {segment.effect === 'reveal' && !reduced
              ? Array.from(segment.text)
                  .slice(0, Math.ceil(Array.from(segment.text).length * progress))
                  .join('')
              : segment.text}
          </p>{/if}
      </div>
    {/key}
    {#if blocked}<button class="sequence-unlock" onclick={() => play(true)}>
        ▶ Tocca per avviare la presentazione
      </button>
    {:else if status === 'unavailable' && url}<button class="sequence-unlock" onclick={recover}>
        Contenuto non disponibile · Riprova
      </button>
    {:else if failed || status === 'buffering'}<span class="sequence-state" role="status">
        {deviceStates[status]}
      </span>{/if}
  {/if}
</div>

{#if nextUrl}
  {#key nextUrl}
    {#if next.type === 'video'}
      <!-- svelte-ignore a11y_media_has_caption -->
      <video hidden muted preload="metadata" src={nextUrl}></video>
    {:else}<img hidden alt="" src={nextUrl} />{/if}
  {/key}
{/if}
