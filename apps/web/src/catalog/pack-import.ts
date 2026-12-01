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
  status: 'staged' | 'validating' | 'candidate' | 'installing' | 'installed' | 'invalid';
  completed: number;
  total: number;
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

export function createPackBatch(files: readonly File[]) {
  return {
    id: newBatchId(),
    files: files.map(file => ({
      file,
      bytes: isZip(file) ? zipPrefix.length + Math.ceil(file.size / 3) * 4 + zipSuffix.length : file.size,
    })),
    received: 0,
  };
}

export type PackBatch = ReturnType<typeof createPackBatch>;

function parseReply(status: number, value: unknown, acceptDiagnostic: boolean) {
  const payload = value as { status?: string; files?: unknown; error?: { code?: string; message?: string } } | undefined;
  if (payload && status >= 200 && status < 300) return payload;
  if (acceptDiagnostic && (status === 422 || status === 409) && payload?.status === 'invalid' && Array.isArray(payload.files)) {
    return payload;
  }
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
        resolve(parseReply(xhr.status, xhr.response, false));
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
  return parseReply(response.status, payload, body !== undefined);
};

function batchReport(payload: unknown, fileCount: number): BatchReport {
  const report = payload as Partial<BatchReport> | undefined;
  if (!report || typeof report.valid !== 'boolean' || !Array.isArray(report.files) || !Array.isArray(report.errors) ||
    !(report.status === 'invalid' && !report.valid || report.status === 'installed' && report.valid && report.files.length === fileCount)) {
    throw new ApiError(200, 'invalid_response');
  }
  return report as BatchReport;
}

function watchActivation(path: string, total: number, signal: AbortSignal, notify: (progress: BatchProgress) => void,
  request: Transport) {
  const controller = new AbortController();
  const pollSignal = AbortSignal.any([signal, controller.signal]);
  let timer: ReturnType<typeof setTimeout>;
  let completed = 0;
  async function poll() {
    try {
      const progress = await request(`${path}/progress`, undefined, pollSignal) as ProgressReport;
      if (!pollSignal.aborted && progress?.status === 'installing' && progress.total === total &&
        Number.isInteger(progress.completed) && progress.completed > completed && progress.completed <= total) {
        completed = progress.completed;
        notify({ phase: 'activation', completed, total, committed: false });
      }
    } catch {
      // The install request remains the source of the final result if polling is interrupted.
    }
    if (!pollSignal.aborted) timer = setTimeout(poll, 350);
  }
  void poll();
  return () => {
    controller.abort();
    clearTimeout(timer);
  };
}

export async function runPackBatch(batch: PackBatch, signal: AbortSignal,
  notify: (progress: BatchProgress) => void, request: Transport = requestBatch): Promise<BatchReport> {
  const path = `${catalogPath}/${batch.id}`;
  const fileCount = batch.files.length;
  const uploadTotal = batch.files.reduce((total, file) => total + file.bytes, 0);
  let uploaded = batch.files.slice(0, batch.received).reduce((total, file) => total + file.bytes, 0);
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

  const body = JSON.stringify({ fileCount });
  notify({ phase: 'activation', completed: 0, total: fileCount, committed: false });
  const pending = request(`${path}/install`, body, signal);
  const stop = watchActivation(path, fileCount, signal, notify, request);
  try {
    const result = batchReport(await pending, fileCount);
    signal.throwIfAborted();
    if (result.status === 'installed') {
      notify({ phase: 'activation', completed: fileCount, total: fileCount, committed: true });
    }
    return result;
  } finally {
    stop();
  }
}
