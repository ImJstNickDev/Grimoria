import { io, type Socket } from 'socket.io-client';

declare global {
  interface Window {
    grimoriaRuntimeTiming?: (phase: 'invalidation', cursor: string) => void;
  }
}


export type LiveNotification = { id: string; senderName: string; message: string; createdAt: string };
export type LivePlayer = { accountId: string; displayName: string };
export type LiveCheckpoint = { sessionId: string | null; cursor: string | null };
type LiveStatus = 'idle' | 'connecting' | 'synchronizing' | 'ready' | 'reconnecting' | 'revoked';

export interface LiveState {
  campaignId: string | null;
  sessionId: string | null;
  status: LiveStatus;
  notifications: LiveNotification[];
  onlinePlayers: LivePlayer[] | null;
  invalidation?: { revision: number; reset: boolean; kinds: string[]; initialSnapshot?: LiveCheckpoint };
}

export const initialLiveState: LiveState = {
  campaignId: null,
  sessionId: null,
  status: 'idle',
  notifications: [],
  onlinePlayers: null,
};

export interface NotificationCommand {
  protocolVersion: 1;
  type: 'notification.send';
  commandId: string;
  expectedRevision: string | null;
  payload: { recipientId: string; message: string };
}

interface CommandProblem { code: string; message: string }
interface NotificationResult {
  protocolVersion: 1;
  commandId: string;
  status: 'applied' | 'conflict';
  revision: string | null;
  notificationId?: string;
  error?: CommandProblem;
}

interface Subscription {
  campaignId: string;
  sessionId: string | null;
  sync: {
    mode: 'snapshot' | 'replay';
    cursor: string | null;
    events: { cursor: string; kind: string }[];
    notifications: LiveNotification[];
  };
}

type Acknowledgement<T> = { ok: true; data: T } |
  { ok: false; protocolVersion: 1; correlationId: string; error: CommandProblem };

type RevocationReason = 'campaign_access_lost' | 'session_invalid' | 'heartbeat_expired' | 'view_unavailable';

interface ServerEvents {
  sync: (data: Subscription) => void;
  presence: (data: { campaignId: string; sessionId: string; players: LivePlayer[] }) => void;
  revoked: (data: {
    campaignId: string | null;
    reason: RevocationReason;
  }) => void;
}

interface CampaignEnvelope {
  protocolVersion: 1;
  campaignId: string;
}

interface ClientEvents {
  subscribe: (payload: CampaignEnvelope & { cursor: string | null }, ack: (result: Acknowledgement<Subscription>) => void) => void;
  unsubscribe: (payload: CampaignEnvelope) => void;
  heartbeat: (payload: CampaignEnvelope) => void;
  command: (
    payload: NotificationCommand & { campaignId: string; sessionId: string },
    ack: (result: Acknowledgement<NotificationResult>) => void,
  ) => void;
}

type LiveSocket = Pick<Socket<ServerEvents, ClientEvents>,
  'active' | 'connected' | 'on' | 'emit' | 'timeout' | 'connect' | 'disconnect'>;

interface LiveOptions {
  onChange: (state: LiveState) => void;
  onSessionInvalid: () => void;
  createSocket?: () => LiveSocket;
}

export class LiveCommandError extends Error {
  code: string;

  constructor(code: string) {
    super(code);
    this.code = code;
  }
}

const ackTimeout = 5_000;
const heartbeatInterval = 10_000;
const retryInterval = 1_500;
const replayHistoryLimit = 256;

export function createLiveClient({
  onChange,
  onSessionInvalid,
  createSocket = () => io({ autoConnect: false, forceNew: true, path: '/socket.io' }),
}: LiveOptions) {
  let state = initialLiveState;
  let socket: LiveSocket | undefined;
  let cursor: string | null = null;
  let synchronized = false;
  let generation = 0;
  let revision = 0;
  let retry: ReturnType<typeof setTimeout> | undefined;
  let heartbeat: ReturnType<typeof setInterval> | undefined;
  let stopped = false;
  let pageHidden = false;
  const seen = new Set<string>();
  const dismissed = new Set<string>();

  function publish(next: Partial<LiveState>) {
    state = { ...state, ...next };
    onChange(state);
  }

  function invalidation(reset: boolean, kinds: string[] = [], initialSnapshot?: LiveCheckpoint) {
    return { revision: ++revision, reset, kinds, initialSnapshot };
  }

  function discardProjection() {
    cursor = null;
    seen.clear();
    dismissed.clear();
  }

  function pause(status: LiveStatus) {
    generation++;
    clearTimeout(retry);
    publish({ status, notifications: [], onlinePlayers: null });
  }

  function revoke(reason: RevocationReason) {
    generation++;
    clearTimeout(retry);
    discardProjection();
    const permanent = reason === 'campaign_access_lost' || reason === 'session_invalid';
    publish({
      status: permanent ? 'revoked' : 'reconnecting',
      sessionId: null,
      notifications: [],
      onlinePlayers: null,
      invalidation: invalidation(true),
    });
    if (reason === 'session_invalid') onSessionInvalid();
    if (permanent) socket?.disconnect();
    else scheduleActivation();
  }

  function applySync(data: Subscription, restoreCampaignView = false) {
    const { sync, sessionId } = data;
    const initialSnapshot = !synchronized && !restoreCampaignView && sync.mode === 'snapshot' && !sync.events.length
      ? { sessionId, cursor: sync.cursor }
      : undefined;
    synchronized = true;
    const sessionChanged = sessionId !== state.sessionId;
    const reset = sync.mode === 'snapshot' || sessionChanged;
    if (reset) seen.clear();
    if (sessionChanged) dismissed.clear();
    const kinds = new Set<string>();
    for (const event of sync.events) {
      if (seen.has(event.cursor)) continue;
      seen.add(event.cursor);
      kinds.add(event.kind);
      if (event.kind === 'character.sheet_changed' && typeof window !== 'undefined') {
        window.grimoriaRuntimeTiming?.('invalidation', event.cursor);
      }
      if (seen.size > replayHistoryLimit) {
        const oldest = seen.values().next().value;
        if (oldest) seen.delete(oldest);
      }
    }
    cursor = sync.cursor;
    const reloadView = reset || restoreCampaignView;
    const notices = new Map(sync.notifications.map((notice) => [notice.id, notice]));
    publish({
      status: 'ready',
      sessionId,
      notifications: sessionId ? [...notices.values()].filter((notice) => !dismissed.has(notice.id)) : [],
      onlinePlayers: reset ? null : state.onlinePlayers,
      invalidation: reloadView || kinds.size ? invalidation(reloadView, [...kinds], initialSnapshot) : state.invalidation,
    });
  }

  function scheduleActivation() {
    clearTimeout(retry);
    if (!socket || pageHidden || globalThis.document?.hidden || globalThis.navigator?.onLine === false) return;
    retry = setTimeout(activate, retryInterval);
  }

  function synchronize() {
    const currentSocket = socket;
    const { campaignId } = state;
    if (!campaignId || !currentSocket?.connected || state.status === 'synchronizing' || state.status === 'revoked') return;

    // The workspace hides its REST projection on disconnect. An empty replay
    // can confirm access without delivering any new campaign events.
    const restoreCampaignView = state.status === 'reconnecting';
    pause('synchronizing');
    const attempt = generation;
    // A polling payload can carry the ack and the first presence update in one batch.
    // Apply the ack synchronously so subsequent packets see the accepted subscription.
    currentSocket.timeout(ackTimeout).emit('subscribe', {
      protocolVersion: 1,
      campaignId,
      cursor,
    }, (error, result) => {
      if (attempt !== generation) return;
      if (error || !result) {
        revoke('view_unavailable');
      } else if (!result.ok) {
        if (result.error.code === 'unauthorized') revoke('session_invalid');
        else if (['not_found', 'forbidden'].includes(result.error.code)) revoke('campaign_access_lost');
        else revoke('view_unavailable');
      } else if (result.data?.campaignId === campaignId && result.data.sync) {
        applySync(result.data, restoreCampaignView);
      } else {
        revoke('view_unavailable');
      }
    });
  }

  function activate() {
    if (!socket || pageHidden || state.status === 'revoked' || globalThis.navigator?.onLine === false) return;
    if (socket.connected) synchronize();
    else socket.connect();
  }

  function onVisibilityChange() {
    if (!globalThis.document?.hidden) activate();
  }

  function onPageShow() {
    pageHidden = false;
    activate();
  }

  function onPageHide() {
    pageHidden = true;
    onOffline();
  }

  function onOffline() {
    if (!socket || state.status === 'revoked') return;
    const currentSocket = socket;
    pause('reconnecting');
    currentSocket.disconnect();
  }

  function select(campaignId: string | null) {
    if (stopped || state.campaignId === campaignId) return;

    const previous = socket;
    socket = undefined;
    generation++;
    clearTimeout(retry);
    clearInterval(heartbeat);
    discardProjection();
    synchronized = false;
    if (previous?.connected && state.campaignId) {
      previous.emit('unsubscribe', { protocolVersion: 1, campaignId: state.campaignId });
    }
    previous?.disconnect();
    publish({
      campaignId,
      sessionId: null,
      status: campaignId ? 'connecting' : 'idle',
      notifications: [],
      onlinePlayers: null,
      invalidation: undefined,
    });
    if (!campaignId) return;

    const currentSocket = createSocket();
    socket = currentSocket;
    currentSocket.on('connect', () => {
      if (socket === currentSocket) synchronize();
    });
    currentSocket.on('disconnect', (reason) => {
      if (socket !== currentSocket || state.status === 'revoked') return;
      if (state.status !== 'reconnecting') pause('reconnecting');
      if (reason === 'io server disconnect') {
        onSessionInvalid();
        scheduleActivation();
      }
    });
    currentSocket.on('connect_error', (error) => {
      if (socket !== currentSocket || state.status === 'revoked') return;
      if (error.message === 'session_invalid') revoke('session_invalid');
      else {
        pause('reconnecting');
        if (!currentSocket.active) scheduleActivation();
      }
    });
    currentSocket.on('sync', (data) => {
      if (socket === currentSocket && state.status === 'ready' && data.campaignId === campaignId) {
        applySync(data);
      }
    });
    currentSocket.on('presence', (data) => {
      if (socket === currentSocket && state.status === 'ready' && state.sessionId
        && data.campaignId === campaignId && data.sessionId === state.sessionId) {
        publish({ onlinePlayers: data.players });
      }
    });
    currentSocket.on('revoked', ({ campaignId: affected, reason }) => {
      if (socket === currentSocket && (!affected || campaignId === affected)) revoke(reason);
    });
    heartbeat = setInterval(() => {
      if (currentSocket.connected && state.status === 'ready') {
        currentSocket.emit('heartbeat', { protocolVersion: 1, campaignId });
      }
    }, heartbeatInterval);
    if (globalThis.navigator?.onLine === false) pause('reconnecting');
    else activate();
  }

  async function send(campaignId: string, sessionId: string, command: NotificationCommand) {
    const currentSocket = socket;
    if (!currentSocket?.connected || state.status !== 'ready'
      || state.campaignId !== campaignId || state.sessionId !== sessionId) {
      throw new LiveCommandError('not_ready');
    }

    const attempt = generation;
    const result = await currentSocket.timeout(ackTimeout).emitWithAck('command', {
      ...command,
      campaignId,
      sessionId,
    }).catch(() => { throw new LiveCommandError('uncertain'); });
    if (attempt !== generation || state.sessionId !== sessionId || typeof result?.ok !== 'boolean') {
      throw new LiveCommandError('uncertain');
    }
    if (!result.ok) {
      if (result.error.code === 'unauthorized') revoke('session_invalid');
      else if (['not_found', 'forbidden'].includes(result.error.code)) synchronize();
      throw new LiveCommandError(result.error.code);
    }
    if (result.data?.commandId !== command.commandId || result.data.protocolVersion !== 1
      || (result.data.status !== 'applied' && result.data.status !== 'conflict')) {
      throw new LiveCommandError('uncertain');
    }
    return result.data;
  }

  function markDismissed(campaignId: string, sessionId: string, notificationId: string) {
    if (state.campaignId !== campaignId || state.sessionId !== sessionId) return;
    dismissed.add(notificationId);
    publish({ notifications: state.notifications.filter((notice) => notice.id !== notificationId) });
  }

  globalThis.window?.addEventListener('online', activate);
  globalThis.window?.addEventListener('offline', onOffline);
  globalThis.window?.addEventListener('pageshow', onPageShow);
  globalThis.window?.addEventListener('pagehide', onPageHide);
  globalThis.document?.addEventListener('visibilitychange', onVisibilityChange);

  return {
    select,
    send,
    markDismissed,
    stop() {
      select(null);
      stopped = true;
      globalThis.window?.removeEventListener('online', activate);
      globalThis.window?.removeEventListener('offline', onOffline);
      globalThis.window?.removeEventListener('pageshow', onPageShow);
      globalThis.window?.removeEventListener('pagehide', onPageHide);
      globalThis.document?.removeEventListener('visibilitychange', onVisibilityChange);
    },
  };
}

export type LiveClient = ReturnType<typeof createLiveClient>;
