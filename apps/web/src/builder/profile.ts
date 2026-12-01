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

export type ProfileField = typeof profileDetails[number]['key'] | typeof profileNotes[number]['key'] | 'backstory';
export type CharacterProfile = Partial<Record<ProfileField, string>>;

export function profileValidationError(profile: CharacterProfile | undefined): string {
  if (!profile) return '';
  const groups = [
    {fields: profileDetails, limit: 100, multiline: false},
    {fields: profileNotes, limit: 2000, multiline: true},
    {fields: [{key: 'backstory', label: 'Storia personale'}] as const, limit: 12000, multiline: true},
  ];
  for (const {fields, limit, multiline} of groups) {
    for (const {key, label} of fields) {
      const raw = profile[key] ?? '';
      // Match the server: trim Unicode whitespace in single-line fields only.
      const value = multiline ? raw : raw.replace(/^\p{White_Space}+|\p{White_Space}+$/gu, '');
      if ([...value].length > limit) return `${label} può contenere al massimo ${limit} caratteri.`;
      const controls = multiline ? value.replace(/[\t\r\n]/g, '') : value;
      if (/\p{Cc}/u.test(controls)) return `Rimuovi i caratteri di controllo da ${label}.`;
    }
  }
  return '';
}
