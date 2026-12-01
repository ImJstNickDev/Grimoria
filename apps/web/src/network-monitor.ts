import type { ServerCheck } from './status-client';

interface NetworkState {
  browserOffline: boolean;
  checking: boolean;
  serverCheck?: ServerCheck;
  checkedAt?: Date;
}

interface NetworkMonitorOptions {
  check(signal: AbortSignal): Promise<ServerCheck>;
  onChange(state: NetworkState): void;
}

export function createNetworkMonitor({ check, onChange }: NetworkMonitorOptions) {
  let state: NetworkState = { browserOffline: false, checking: false };
  let active: AbortController | undefined;
  let stopped = false;

  function update(changes: Partial<NetworkState>) {
    state = { ...state, ...changes };
    onChange(state);
  }

  function cancelCheck() {
    const current = active;
    active = undefined;
    current?.abort();
  }

  async function refresh() {
    if (stopped || state.browserOffline || active) return;

    const controller = new AbortController();
    active = controller;
    update({ checking: true });

    const result = await check(controller.signal);
    if (active !== controller) return;

    active = undefined;
    update({ serverCheck: result, checkedAt: new Date(), checking: false });
  }

  function setOnline(online: boolean) {
    const browserOffline = !online;
    if (stopped || state.browserOffline === browserOffline) return;

    cancelCheck();
    update({ browserOffline, serverCheck: undefined, checking: false });
    if (online) void refresh();
  }

  function stop() {
    stopped = true;
    cancelCheck();
  }

  return { refresh, setOnline, stop };
}
