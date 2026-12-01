export const profileDetails = [
  {key: 'gender', label: 'Genere'},
  {key: 'alignment', label: 'Allineamento'},
  {key: 'age', label: 'Età'},
  {key: 'height', label: 'Altezza'},
  {key: 'weight', label: 'Peso'},
  {key: 'eyes', label: 'Occhi'},
  {key: 'skin', label: 'Pelle'},
  {key: 'hair', label: 'Capelli'},
] as const;

export const profileNotes = [
  {key: 'appearance', label: 'Aspetto'},
  {key: 'personalityTraits', label: 'Tratti della personalità'},
  {key: 'ideals', label: 'Ideali'},
  {key: 'bonds', label: 'Legami'},
  {key: 'flaws', label: 'Difetti'},
] as const;

export const backstoryLabel = 'Backstory';
export const backstoryLimit = 12000;

export type ProfileField = typeof profileDetails[number]['key'] | typeof profileNotes[number]['key'] | 'backstory';
export type MeasureField = 'age' | 'height' | 'weight';

export const measureUnits = {
  age: ['year'],
  height: ['cm', 'in'],
  weight: ['kg', 'lb'],
} as const;

export type MeasureUnit = typeof measureUnits[MeasureField][number];
export type ProfileMeasure = { value: number; unit: MeasureUnit };

export const alignments = {
  'lawful-good': { it: 'Legale buono', en: 'Lawful good' },
  'neutral-good': { it: 'Neutrale buono', en: 'Neutral good' },
  'chaotic-good': { it: 'Caotico buono', en: 'Chaotic good' },
  'lawful-neutral': { it: 'Legale neutrale', en: 'Lawful neutral' },
  neutral: { it: 'Neutrale puro', en: 'True neutral' },
  'chaotic-neutral': { it: 'Caotico neutrale', en: 'Chaotic neutral' },
  'lawful-evil': { it: 'Legale malvagio', en: 'Lawful evil' },
  'neutral-evil': { it: 'Neutrale malvagio', en: 'Neutral evil' },
  'chaotic-evil': { it: 'Caotico malvagio', en: 'Chaotic evil' },
} as const;

type AlignmentCode = keyof typeof alignments;
export type ProfileAlignment = { code: AlignmentCode };
export type ProfileDetailValue = string | ProfileMeasure | ProfileAlignment;

type StructuredField = MeasureField | 'alignment';
export type CharacterProfile = Partial<Record<Exclude<ProfileField, StructuredField>, string>
  & Record<MeasureField, string | ProfileMeasure>
  & { alignment: string | ProfileAlignment }>;

export function profileLocale() {
  return typeof document === 'undefined' ? 'it' : document.documentElement.lang || 'it';
}

export function alignmentName(code: AlignmentCode, locale: string) {
  return alignments[code][language(locale)];
}

function language(locale: string) {
  return locale.split('-')[0].toLowerCase() === 'en' ? 'en' : 'it';
}

function validMeasureValue(value: number, field: MeasureField) {
  return field === 'age' ? Number.isSafeInteger(value) && value >= 0 : Number.isFinite(value) && value > 0;
}

// A blank field clears the optional value. Invalid text remains in the editor.
export function parseMeasure(text: string, field: MeasureField, locale: string): number | undefined | null {
  const value = text.trim();
  if (!value) return undefined;
  const decimal = new Intl.NumberFormat(locale).formatToParts(1.1).find(part => part.type === 'decimal')?.value ?? '.';
  const normalized = value.replace(decimal, '.');
  if (decimal !== '.' && value.includes('.')) return null;
  const pattern = field === 'age' ? /^\d+$/u : /^(?:\d+(?:\.\d*)?|\.\d+)$/u;
  if (!pattern.test(normalized)) return null;
  const number = Number(normalized);
  return validMeasureValue(number, field) ? number : null;
}

export function formatMeasureInput(value: number, locale: string) {
  return new Intl.NumberFormat(locale, {useGrouping: false, maximumSignificantDigits: 17}).format(value);
}

const metricFactor: Record<MeasureUnit, number> = {year: 1, cm: 1, in: 2.54, kg: 1, lb: 0.45359237};

export function convertMeasure(measure: ProfileMeasure, unit: MeasureUnit): ProfileMeasure {
  return {value: measure.value * (metricFactor[measure.unit] / metricFactor[unit]), unit};
}

export function unitName(unit: MeasureUnit, locale: string, amount?: number) {
  if (unit !== 'year') return unit;
  if (language(locale) === 'en') return amount === 1 ? 'year' : 'years';
  return amount === 1 ? 'anno' : 'anni';
}

export function formatMeasure(measure: ProfileMeasure, locale: string) {
  const number = new Intl.NumberFormat(locale, {maximumSignificantDigits: 16}).format(measure.value);
  return `${number} ${unitName(measure.unit, locale, measure.value)}`;
}

export function formatProfileDetail(value: ProfileDetailValue | undefined, locale: string) {
  if (value === undefined) return '';
  if (typeof value === 'string') return value;
  return 'code' in value ? alignmentName(value.code, locale) : formatMeasure(value, locale);
}

export const measureErrors: Record<MeasureField, string> = {
  age: 'Inserisci un numero intero di anni da 0 in su.',
  height: 'Inserisci un’altezza maggiore di zero.',
  weight: 'Inserisci un peso maggiore di zero.',
};

export function profileValidationError(profile: CharacterProfile | undefined): string {
  if (!profile) return '';
  const groups = [
    {fields: profileDetails, limit: 100, multiline: false},
    {fields: profileNotes, limit: 2000, multiline: true},
    {fields: [{key: 'backstory', label: backstoryLabel}] as const, limit: backstoryLimit, multiline: true},
  ];
  for (const {fields, limit, multiline} of groups) {
    for (const {key, label} of fields) {
      const raw = profile[key];
      if (raw === undefined) continue;
      if (typeof raw !== 'string') {
        if ('code' in raw) {
          if (!Object.hasOwn(alignments, raw.code)) return 'Scegli un allineamento valido.';
        } else if (key === 'age' || key === 'height' || key === 'weight') {
          if (!(measureUnits[key] as readonly MeasureUnit[]).includes(raw.unit) || !validMeasureValue(raw.value, key)) {
            return measureErrors[key];
          }
        }
        continue;
      }
      const preserveText = key === 'age' || key === 'height' || key === 'weight' || key === 'alignment';
      const value = multiline || preserveText ? raw : raw.replace(/^\p{White_Space}+|\p{White_Space}+$/gu, '');
      if ([...value].length > limit) return `${label} può contenere al massimo ${limit} caratteri.`;
      const controls = multiline ? value.replace(/[\t\r\n]/g, '') : value;
      if (/\p{Cc}/u.test(controls)) return `Rimuovi i caratteri di controllo da ${label}.`;
    }
  }
  return '';
}
