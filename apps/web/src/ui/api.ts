interface Options {
  method?: string;
  body?: unknown;
  signal?: AbortSignal;
}

export class ApiError extends Error {
  readonly status: number;
  readonly code: string;
  readonly detail?: string;

  constructor(status: number, code: string, detail?: string) {
    super(code);
    this.name = 'ApiError';
    this.status = status;
    this.code = code;
    this.detail = detail;
  }
}

export const sessionInvalidEvent = 'grimoria:session-invalid';

export async function api<T>(path: string, options: Options = {}): Promise<T> {
  const body = JSON.stringify(options.body);
  const headers: Record<string, string> = { Accept: 'application/json' };
  if (body !== undefined) headers['Content-Type'] = 'application/json';

  const response = await fetch(`/api/v1${path}`, {
    cache: 'no-store',
    credentials: 'same-origin',
    redirect: 'error',
    method: options.method,
    signal: options.signal,
    headers,
    body,
  });

  if (response.status === 204) return undefined as T;
  const payload = await response.json().catch(() => undefined);
  if (!response.ok) {
    if (response.status === 401 && !path.startsWith('/auth/') && path !== '/setup') {
      window.dispatchEvent(new Event(sessionInvalidEvent));
    }
    const code = typeof payload?.error?.code === 'string' ? payload.error.code : 'http_error';
    const detail = typeof payload?.error?.message === 'string' ? payload.error.message : undefined;
    throw new ApiError(response.status, code, detail);
  }
  if (payload === undefined) throw new ApiError(response.status, 'invalid_response');
  return payload as T;
}

export function errorMessage(error: unknown, fallback = 'Operazione non riuscita. Riprova.'): string {
  if (error instanceof ApiError) {
    switch (error.status) {
      case 401: return 'La sessione non è più attiva. Accedi di nuovo.';
      case 403: return 'Il tuo account non ha il permesso per questa operazione.';
      case 404: return 'La risorsa non è più disponibile.';
      case 429: return 'Troppi tentativi. Attendi prima di riprovare.';
    }
  }
  return fallback;
}
