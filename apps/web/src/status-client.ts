import { parseStatusResponse, STATUS_PATH, type StatusResponse } from '@grimoria/protocol';

export type ServerCheck =
  | { kind: 'ready'; status: StatusResponse }
  | { kind: 'http-error'; statusCode: number; correlationId?: string }
  | { kind: 'unsupported-version'; version: number; statusCode?: number; correlationId?: string }
  | { kind: 'redirect' }
  | { kind: 'invalid-response' }
  | { kind: 'timeout' }
  | { kind: 'unreachable' };

const redirectStatusCodes = new Set([301, 302, 303, 307, 308]);

export async function checkServer(
  transport: typeof fetch = fetch,
  timeoutMs = 4_000,
  signal?: AbortSignal,
): Promise<ServerCheck> {
  const request = new AbortController();
  const abort = () => request.abort();
  signal?.addEventListener('abort', abort, { once: true });
  if (signal?.aborted) abort();

  let timedOut = false;
  const timeout = setTimeout(() => {
    timedOut = true;
    abort();
  }, timeoutMs);

  try {
    const response = await transport(STATUS_PATH, {
      cache: 'no-store',
      headers: { Accept: 'application/json' },
      redirect: 'manual',
      signal: request.signal,
    });

    if (response.type === 'opaqueredirect' || redirectStatusCodes.has(response.status)) {
      return { kind: 'redirect' };
    }

    const body = await response.text();
    let payload: unknown;
    try {
      payload = JSON.parse(body);
    } catch {
      payload = undefined;
    }
    const result = parseStatusResponse(payload);

    if (result.kind === 'unsupported-version') {
      const correlationId = typeof payload === 'object' && payload !== null && 'correlationId' in payload
        ? payload.correlationId
        : undefined;
      return {
        ...result,
        ...(!response.ok && { statusCode: response.status }),
        ...(typeof correlationId === 'string' && correlationId.trim() && { correlationId }),
      };
    }

    if (!response.ok) {
      return {
        kind: 'http-error',
        statusCode: response.status,
        ...(result.kind === 'api-error' && { correlationId: result.value.correlationId }),
      };
    }

    if (result.kind === 'ok') return { kind: 'ready', status: result.value };
    return { kind: 'invalid-response' };
  } catch {
    return { kind: timedOut ? 'timeout' : 'unreachable' };
  } finally {
    clearTimeout(timeout);
    signal?.removeEventListener('abort', abort);
  }
}
