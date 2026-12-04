import { ApiError, api, sessionInvalidEvent } from '../ui/api';

export type Audience = 'private' | 'campaign' | 'character';

export interface Asset {
  id: string;
  name: string;
  mediaType: string;
  sizeBytes: number;
  durationMs?: number;
  audience?: Audience;
  characterId?: string;
}

export interface Character {
  id: string;
  name: string;
  status: 'active' | 'inactive' | 'archived';
}

const mediaTypes: Readonly<Record<string, string>> = {
  png: 'image/png',
  jpg: 'image/jpeg',
  jpeg: 'image/jpeg',
  webp: 'image/webp',
  pdf: 'application/pdf',
  txt: 'text/plain',
  mp4: 'video/mp4',
  webm: 'video/webm',
};

export const acceptedFiles = Object.keys(mediaTypes).map(extension => `.${extension}`).join(',');

export const maxBytes = 5 * 1024 * 1024;

export function mediaType(file: File): string | undefined {
  const match = /\.([a-z0-9]+)$/i.exec(file.name);
  return match && Object.hasOwn(mediaTypes, match[1].toLowerCase())
    ? mediaTypes[match[1].toLowerCase()]
    : undefined;
}

export function asBase64(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.addEventListener('load', () => {
      if (typeof reader.result !== 'string') {
        reject(new Error('File non leggibile.'));
        return;
      }
      resolve(reader.result.slice(reader.result.indexOf(',') + 1));
    }, { once: true });
    reader.addEventListener('error', () => reject(reader.error), { once: true });
    reader.readAsDataURL(file);
  });
}

const format = new Intl.NumberFormat('it', { maximumFractionDigits: 1 });

export function sizeLabel(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${format.format(bytes / 1024)} KiB`;
  return `${format.format(bytes / (1024 * 1024))} MiB`;
}

export interface MediaLimits {
  maxVideoBytes: number;
  quotaBytes: number;
  availableBytes: number;
  concurrentUploads: number;
  maxDurationMs: number;
}

export function mediaLimits(campaignId: string, signal?: AbortSignal): Promise<MediaLimits> {
  return api(`/campaigns/${encodeURIComponent(campaignId)}/assets/media-limits`, { signal });
}

export function uploadVideo(
  campaignId: string,
  file: File,
  signal: AbortSignal,
  onProgress: (sentBytes: number) => void,
): Promise<Asset> {
  return new Promise((resolve, reject) => {
    signal.throwIfAborted();
    const xhr = new XMLHttpRequest();
    const abort = () => xhr.abort();
    signal.addEventListener('abort', abort, { once: true });
    xhr.addEventListener('loadend', () => signal.removeEventListener('abort', abort), { once: true });
    xhr.upload.addEventListener('progress', event => onProgress(event.loaded));
    // Upload "load" confirms transmission only. Server validation still has to respond.
    xhr.upload.addEventListener('load', () => onProgress(file.size));
    xhr.addEventListener('load', () => {
      if (xhr.status === 401) window.dispatchEvent(new Event(sessionInvalidEvent));
      if (xhr.status !== 201 || !xhr.response?.id) {
        const error = xhr.response?.error;
        reject(new ApiError(xhr.status, error?.code ?? 'http_error', error?.message));
      } else {
        resolve(xhr.response as Asset);
      }
    });
    xhr.addEventListener('error', () => reject(new Error('Trasferimento interrotto.')));
    xhr.addEventListener('abort', () => reject(new DOMException('Caricamento annullato.', 'AbortError')));
    xhr.open('PUT', `/api/v1/campaigns/${encodeURIComponent(campaignId)}/assets/video`);
    xhr.responseType = 'json';
    xhr.setRequestHeader('Content-Type', 'application/octet-stream');
    xhr.setRequestHeader('X-Grimoria-Filename', encodeURIComponent(file.name));
    xhr.setRequestHeader('X-Grimoria-Size', String(file.size));
    xhr.send(file);
  });
}

export function durationLabel(durationMs: number): string {
  const seconds = Math.floor(durationMs / 1000);
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`;
}
