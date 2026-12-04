import { read } from './api';
import { estimateOffset } from './timeline';

// Map the browser's monotonic clock to server time. Wall-clock changes on the tablet are irrelevant.
function sampleClock(campaign: string, receive: (offset: number) => void) {
  let initialized = false;
  let active: AbortController | undefined;
  let timeout: ReturnType<typeof setTimeout>;
  async function sample() {
    active?.abort();
    clearTimeout(timeout);
    const ctl = new AbortController();
    active = ctl;
    const samples = [];
    try {
      for (let i = 0; i < 5; i++) {
        const start = performance.now();
        const { serverMs } = await read<{ serverMs: number }>(campaign, '/clock', ctl.signal);
        const end = performance.now();
        if (ctl.signal.aborted) return;
        samples.push({ rtt: end - start, offset: serverMs - (end + start) / 2 });
        if (!initialized || i === 4) {
          receive(estimateOffset(samples));
          initialized = true;
        }
      }
    } catch {
      /* Retry after a transient loss or on the online event. */
    }
    if (!ctl.signal.aborted) timeout = setTimeout(sample, samples.length ? 60000 : 4000);
  }
  const foreground = () => {
    if (!document.hidden) void sample();
  };
  void sample();
  document.addEventListener('visibilitychange', foreground);
  window.addEventListener('online', foreground);
  return () => {
    active?.abort();
    clearTimeout(timeout);
    document.removeEventListener('visibilitychange', foreground);
    window.removeEventListener('online', foreground);
  };
}

type Listener = (offset: number) => void;
type CampaignClock = { listeners: Set<Listener>; stop: () => void; offset?: number };
const clocks = new Map<string, CampaignClock>();

export function observeClock(campaign: string, listener: Listener) {
  let clock = clocks.get(campaign);
  if (!clock) {
    const shared: CampaignClock = { listeners: new Set(), stop: () => {} };
    shared.stop = sampleClock(campaign, (offset) => {
      shared.offset = offset;
      shared.listeners.forEach((callback) => callback(offset));
    });
    clock = shared;
    clocks.set(campaign, shared);
  }
  clock.listeners.add(listener);
  if (clock.offset !== undefined) listener(clock.offset);
  return () => {
    clock.listeners.delete(listener);
    if (!clock.listeners.size) {
      clock.stop();
      clocks.delete(campaign);
    }
  };
}
