export type Segment = {
  id: string;
  type: 'text' | 'image' | 'video' | 'animation';
  durationMs: number;
  text?: string;
  assetId?: string;
  fit?: 'contain' | 'cover';
  effect?: 'none' | 'fade' | 'reveal' | 'zoom';
  muted?: boolean;
  startMs?: number;
};
export type Sequence = { segments: Segment[]; ending: 'end' | 'hold' };
export type Playback = {
  id: string;
  revision: number;
  programRevision?: number;
  status: 'preparing' | 'playing' | 'paused' | 'ended';
  positionMs: number;
  anchorServerMs: number | null;
  durationMs: number;
  accountIds?: string[];
};
export const deviceStates = {
  loading: 'Caricamento',
  ready: 'Pronto',
  playing: 'In riproduzione',
  paused: 'In pausa',
  buffering: 'Buffering',
  resyncing: 'Riallineamento',
  suspended: 'Sospeso',
  offline: 'Offline',
  ended: 'Conclusa',
  autoplay_blocked: 'Autoplay bloccato',
  audio_blocked: 'Audio bloccato',
  unsupported: 'Formato non supportato',
  unavailable: 'Contenuto non disponibile',
} as const;
export type DeviceStatus = keyof typeof deviceStates;
export const duration = (segments: Segment[]) => segments.reduce((sum, s) => sum + s.durationMs, 0);
export function timeLabel(ms: number) {
  const seconds = Math.floor(ms / 1000);
  return Math.floor(seconds / 60) + ':' + String(seconds % 60).padStart(2, '0');
}
export function currentPosition(p: Playback, serverMs: number) {
  return Math.min(
    p.durationMs,
    p.positionMs + (p.status === 'playing' ? Math.max(0, serverMs - (p.anchorServerMs ?? serverMs)) : 0),
  );
}
export function locate(segments: Segment[], position: number) {
  let elapsed = Math.max(0, position);
  for (const [index, s] of segments.entries()) {
    if (elapsed < s.durationMs || index === segments.length - 1)
      return { index, elapsed: Math.min(s.durationMs, elapsed) };
    elapsed -= s.durationMs;
  }
  return { index: -1, elapsed: 0 };
}
export function estimateOffset(samples: { rtt: number; offset: number }[]) {
  const best = [...samples]
    .sort((a, b) => a.rtt - b.rtt)
    .slice(0, 3)
    .sort((a, b) => a.offset - b.offset);
  return best[Math.floor(best.length / 2)].offset;
}
export function correction(deltaMs: number) {
  const error = Math.abs(deltaMs);
  return { seek: error >= 500, rate: error < 80 || error >= 500 ? 1 : 1 + Math.sign(deltaMs) * 0.035 };
}
