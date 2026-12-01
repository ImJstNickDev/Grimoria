export function legacyLanguageRuleLabel(description: string) {
  const match = /^languageProficiencies: ([1-9]\d*) × (anyStandard|any)$/.exec(description);
  if (!match) return description;
  const [, quota, selector] = match;
  const unit = quota === '1' ? 'lingua' : 'lingue';
  return `Scegli ${quota} ${unit}${selector === 'anyStandard' ? ' standard' : ''}`;
}
