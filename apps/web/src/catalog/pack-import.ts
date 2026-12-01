import { ApiError, sessionInvalidEvent } from '../ui/api.ts';
import type { Diagnostic } from './api';

const zipPrefix = '{"archiveBase64":"';
const zipSuffix = '"}';
const catalogPath = '/admin/catalog/batches';
export const maxBatchFiles = 128;
export const packFileAccept = '.json,.zip,application/json,application/zip';

export const isPackFile = (file: File) => /\.(json|zip)$/i.test(file.name);
const isZip = (file: File) => /\.zip$/i.test(file.name);

export function readPack(file: File): Promise<string> {
  if (!isZip(file)) return file.text();
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.addEventListener('load', () => {
      const encoded = String(reader.result);
      resolve(zipPrefix + encoded.slice(encoded.indexOf(',') + 1) + zipSuffix);
    });
    reader.addEventListener('error', () => reject(reader.error));
    reader.readAsDataURL(file);
  });
}

export type BatchFileReport = {
  index: number;
  status: 'candidate' | 'invalid' | 'installed';
  valid: boolean;
  alreadyInstalled?: boolean;
  name?: string;
  packId?: string;
  version?: string;
  releaseId?: string;
  errors: Diagnostic[];
};

export type BatchReport = {
  status: 'invalid' | 'installed';
  valid: boolean;
  files: BatchFileReport[];
  errors: Diagnostic[];
};

type ProgressReport = {
  status: 'staged' | 'validating' | 'candidate' | 'queued' | 'installing' | 'installed' | 'invalid' | 'failed';
  completed: number;
  total: number;
  report?: unknown;
  httpStatus?: number;
  error?: { code: string; message: string };
};

export type BatchProgress =
  | { phase: 'upload'; loaded: number; total: number; received: number; fileCount: number }
  | { phase: 'activation'; completed: number; total: number; committed: boolean };

type Transport = (
  path: string, body: Blob | string | undefined, signal: AbortSignal,
  onUpload?: (loaded: number) => void,
) => Promise<unknown>;

function newBatchId() {
  if (typeof crypto.randomUUID === 'function') return crypto.randomUUID();
  // The regular web client can also run over HTTP on a LAN.
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  bytes[6] = (bytes[6] & 15) | 64;
  bytes[8] = (bytes[8] & 63) | 128;
  const hex = Array.from(bytes, byte => byte.toString(16).padStart(2, '0')).join('');
  return [hex.slice(0, 8), hex.slice(8, 12), hex.slice(12, 16), hex.slice(16, 20), hex.slice(20)].join('-');
}

export type BatchPointer = { id: string; fileCount: number; uploadTotal: number };
export type PackBatch = BatchPointer & { files: Array<{ file: File; bytes: number }>; received: number };

export function createPackBatch(input: readonly File[]): PackBatch {
  const files = input.map(file => ({
    file,
    bytes: isZip(file) ? zipPrefix.length + Math.ceil(file.size / 3) * 4 + zipSuffix.length : file.size,
  }));
  return {
    id: newBatchId(), files, received: 0, fileCount: files.length,
    uploadTotal: files.reduce((total, file) => total + file.bytes, 0),
  };
}

export function restorePackBatch(value: unknown): PackBatch | undefined {
  const pointer = value as BatchPointer | undefined;
  if (!pointer || typeof pointer.id !== 'string' || !/^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i.test(pointer.id) ||
    !Number.isInteger(pointer.fileCount) || pointer.fileCount < 1 || pointer.fileCount > maxBatchFiles ||
    !Number.isSafeInteger(pointer.uploadTotal) || pointer.uploadTotal < 0) return undefined;
  return { id: pointer.id, fileCount: pointer.fileCount, uploadTotal: pointer.uploadTotal, files: [], received: pointer.fileCount };
}

const pendingBatchKey = 'grimoria:catalog-import-job';

// A reload needs only the operation ID and upload counters. Files stay in memory.
export function storePackBatch(pointer?: BatchPointer) {
  try {
    if (pointer) {
      const { id, fileCount, uploadTotal } = pointer;
      sessionStorage.setItem(pendingBatchKey, JSON.stringify({ id, fileCount, uploadTotal }));
    } else {
      sessionStorage.removeItem(pendingBatchKey);
    }
  } catch {
    // Import remains usable in this view when the browser restricts storage.
  }
}

export function readStoredPackBatch() {
  try {
    return restorePackBatch(JSON.parse(sessionStorage.getItem(pendingBatchKey) ?? 'null'));
  } catch {
    return undefined;
  }
}

function parseReply(status: number, value: unknown) {
  const payload = value as { error?: { code?: string; message?: string } } | undefined;
  if (payload && status >= 200 && status < 300) return payload;
  if (status === 401) window.dispatchEvent(new Event(sessionInvalidEvent));
  throw new ApiError(status, payload?.error?.code ?? 'http_error', payload?.error?.message);
}

function upload(path: string, body: Blob | string, signal: AbortSignal, onUpload: (loaded: number) => void) {
  return new Promise((resolve, reject) => {
    signal.throwIfAborted();
    const xhr = new XMLHttpRequest();
    const abort = () => xhr.abort();
    xhr.upload.addEventListener('progress', event => onUpload(event.loaded));
    xhr.addEventListener('abort', () => reject(signal.reason));
    xhr.addEventListener('error', () => reject(new TypeError('Pack upload failed')));
    xhr.addEventListener('load', () => {
      try {
        resolve(parseReply(xhr.status, xhr.response));
      } catch (error) {
        reject(error);
      }
    });
    xhr.addEventListener('loadend', () => signal.removeEventListener('abort', abort));
    xhr.open('POST', `/api/v1${path}`);
    xhr.responseType = 'json';
    xhr.setRequestHeader('Accept', 'application/json');
    xhr.setRequestHeader('Content-Type', 'application/json');
    signal.addEventListener('abort', abort, { once: true });
    try {
      xhr.send(body);
    } catch (error) {
      signal.removeEventListener('abort', abort);
      reject(error);
    }
  });
}

const requestBatch: Transport = async (path, body, signal, onUpload) => {
  if (onUpload && body !== undefined) return upload(path, body, signal, onUpload);
  const headers: Record<string, string> = { Accept: 'application/json' };
  if (body !== undefined) headers['Content-Type'] = 'application/json';
  const response = await fetch(`/api/v1${path}`, {
    method: body === undefined ? 'GET' : 'POST', headers, body, signal,
    cache: 'no-store', credentials: 'same-origin', redirect: 'error',
  });
  const payload = await response.json().catch(() => undefined);
  signal.throwIfAborted();
  return parseReply(response.status, payload);
};

function batchReport(payload: unknown, fileCount: number): BatchReport {
  const report = payload as Partial<BatchReport> | undefined;
  if (!report || typeof report.valid !== 'boolean' || !Array.isArray(report.files) || !Array.isArray(report.errors) ||
    !(report.status === 'invalid' && !report.valid || report.status === 'installed' && report.valid && report.files.length === fileCount)) {
    throw new ApiError(200, 'invalid_response');
  }
  return report as BatchReport;
}

function waitForPoll(delay: number, signal: AbortSignal) {
  return new Promise<void>((resolve, reject) => {
    signal.throwIfAborted();
    const timer = setTimeout(() => {
      signal.removeEventListener('abort', abort);
      resolve();
    }, delay);
    function abort() {
      clearTimeout(timer);
      reject(signal.reason);
    }
    signal.addEventListener('abort', abort, { once: true });
  });
}

type BatchOptions = {
  request?: Transport;
  wait?: typeof waitForPoll;
  onStaged?: (pointer: BatchPointer) => void;
};

function transient(error: unknown) {
  if (error instanceof ApiError) return [408, 425, 429].includes(error.status) || error.status >= 500;
  return error instanceof TypeError || (error instanceof DOMException && error.name === 'TimeoutError');
}

const backoff = (attempt: number) => Math.min(500 * 2 ** (attempt - 1), 4000);
const statusPollDelay = 900;
const maxStartAttempts = 4;
const maxPollFailures = 6;

async function followActivation(path: string, fileCount: number, startFirst: boolean, signal: AbortSignal,
  notify: (progress: BatchProgress) => void, request: Transport, wait: typeof waitForPoll) {
  const body = JSON.stringify({ fileCount });
  const timedSignal = () => AbortSignal.any([signal, AbortSignal.timeout(8000)]);
  let needsStart = startFirst;
  let starts = 0;
  let pollFailures = 0;
  let completed = 0;
  notify({ phase: 'activation', completed, total: fileCount, committed: false });

  while (!signal.aborted) {
    if (needsStart) {
      starts += 1;
      try {
        await request(`${path}/start`, body, timedSignal());
      } catch (error) {
        signal.throwIfAborted();
        if (!transient(error)) throw error;
        // The server might have accepted the start before the response was lost.
      }
      needsStart = false;
    }

    let progress: ProgressReport;
    try {
      progress = await request(`${path}/progress`, undefined, timedSignal()) as ProgressReport;
      pollFailures = 0;
    } catch (error) {
      signal.throwIfAborted();
      if (!transient(error) || ++pollFailures >= maxPollFailures) throw error;
      await wait(backoff(pollFailures), signal);
      continue;
    }
    signal.throwIfAborted();

    switch (progress?.status) {
      case 'installed':
      case 'invalid': {
        const result = batchReport(progress.report, fileCount);
        if (result.status !== progress.status) throw new ApiError(200, 'invalid_response');
        if (result.status === 'installed') {
          notify({ phase: 'activation', completed: fileCount, total: fileCount, committed: true });
        }
        return result;
      }
      case 'queued':
      case 'installing':
        if (progress.status === 'installing' && progress.total === fileCount && Number.isInteger(progress.completed) &&
          progress.completed > completed && progress.completed <= fileCount) {
          completed = progress.completed;
          notify({ phase: 'activation', completed, total: fileCount, committed: false });
        }
        await wait(statusPollDelay, signal);
        break;
      case 'staged':
      case 'validating':
      case 'candidate':
      case 'failed':
        if (progress.status === 'failed' && completed) {
          completed = 0;
          notify({ phase: 'activation', completed, total: fileCount, committed: false });
        }
        if (starts >= maxStartAttempts) {
          throw new ApiError(progress.httpStatus ?? 503, progress.error?.code ?? 'import_unavailable');
        }
        needsStart = true;
        await wait(backoff(Math.max(starts, 1)), signal);
        break;
      default:
        throw new ApiError(200, 'invalid_response');
    }
  }
  throw signal.reason;
}

export async function runPackBatch(batch: PackBatch, signal: AbortSignal,
  notify: (progress: BatchProgress) => void,
  { request = requestBatch, wait = waitForPoll, onStaged }: BatchOptions = {}): Promise<BatchReport> {
  const { id, fileCount, uploadTotal } = batch;
  const path = `${catalogPath}/${id}`;
  const startFirst = batch.received < fileCount;
  let uploaded = startFirst ? batch.files.slice(0, batch.received).reduce((total, file) => total + file.bytes, 0) : uploadTotal;
  const notifyUpload = (loaded: number) => notify({
    phase: 'upload', loaded, total: uploadTotal, received: batch.received, fileCount,
  });
  signal.throwIfAborted();
  notifyUpload(uploaded);
  for (let index = batch.received; index < fileCount; index += 1) {
    const { file, bytes } = batch.files[index];
    const body = isZip(file) ? await readPack(file) : file;
    signal.throwIfAborted();
    const stage = await request(`${path}/files/${index}`, body, signal, loaded => {
      if (!signal.aborted) notifyUpload(uploaded + Math.min(loaded, bytes));
    }) as { status?: string; valid?: boolean };
    signal.throwIfAborted();
    if (stage?.status !== 'staged' && stage?.status !== 'invalid') {
      throw new ApiError(200, 'invalid_response');
    }
    batch.received += 1;
    uploaded += bytes;
    notifyUpload(uploaded);
  }

  onStaged?.({ id, fileCount, uploadTotal });
  signal.throwIfAborted();
  return followActivation(path, fileCount, startFirst, signal, notify, request, wait);
}
