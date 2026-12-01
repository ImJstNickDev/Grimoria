export type Audience = 'private' | 'campaign' | 'character';

export interface Asset {
  id: string;
  name: string;
  mediaType: string;
  sizeBytes: number;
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
};

export const acceptedFiles = Object.keys(mediaTypes).map(extension => `.${extension}`).join(',');

export const maxBytes = 5 * 1024 * 1024;

export function mediaType(file: File): string | undefined {
  const match = /\.([a-z]+)$/i.exec(file.name);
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
