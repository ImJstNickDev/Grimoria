import { parseStatusResponse, STATUS_PATH, type StatusResponse } from '@grimoria/protocol';

export type ServerCheck =
  | { kind: 'ready'; status: StatusResponse }
  | { kind: 'http-error'; statusCode: number; correlationId?: string }
  | { kind: 'unsupported-version'; version: number }
  | { kind: 'invalid-response' }
  | { kind: 'timeout' }
  | { kind: 'unreachable' };

export async function checkServer(transport: typeof fetch = fetch, timeoutMs = 4_000): Promise<ServerCheck> {
  const request = new AbortController();
  const timeout = setTimeout(() => request.abort(), timeoutMs);

  try {
    const response = await transport(STATUS_PATH, {
      cache: 'no-store',
      headers: { Accept: 'application/json' },
      redirect: 'error',
      signal: request.signal,
    });

    const body = await response.text();
    let payload: unknown;
    try {
      payload = JSON.parse(body);
    } catch {
      payload = undefined;
    }
    const result = parseStatusResponse(payload);

    if (!response.ok) {
      return {
        kind: 'http-error',
        statusCode: response.status,
        ...(result.kind === 'api-error' && { correlationId: result.value.correlationId }),
      };
    }

    if (result.kind === 'ok') return { kind: 'ready', status: result.value };
    if (result.kind === 'unsupported-version') return result;
    return { kind: 'invalid-response' };
  } catch {
    return { kind: request.signal.aborted ? 'timeout' : 'unreachable' };
  } finally {
    clearTimeout(timeout);
  }
}
