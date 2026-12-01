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
