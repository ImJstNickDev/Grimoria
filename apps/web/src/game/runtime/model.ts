import type { EntryRef } from '../../builder/api';
import type { IconName } from '../../ui/Icon.svelte';
import type { EffectDuration } from '../effects-api';

export type AbilityCode = 'FOR' | 'COS' | 'DES' | 'INT' | 'SAG' | 'CAR';
export type Proficiency = 'none' | 'half' | 'full' | 'double' | 'unknown';
export type CompanionAbility = { code: AbilityCode; label: string; score?: number; modifier?: number };
export type CompanionCheck = { ability: AbilityCode; name: string; value?: number; proficiency?: Proficiency };
export type HeaderMetric = { icon: IconName; label: string; title: string; value: string; unit?: string };
export type HitDie = { id: string; name: string; faces: string; current: number; maximum: number };
export type CompanionEffect = {
  id: string; name: string; source: string; description: string; icon: IconName; modifiers: string[];
  concentration?: boolean; condition?: boolean; duration?: EffectDuration; ruling?: string;
};
export type AttackFavorite = {
  id: string; kind: 'weapon' | 'cantrip' | 'trait'; name: string; reference?: EntryRef;
  attackBonus?: string; saveDc?: number; saveAbility?: string;
  damage: { formula: string; label: string; icon: IconName }[];
};
export type CompetenceGroup = { label: string; icon: IconName; entries: { name: string; source: string }[] };

export const proficiencyLabels: Record<Proficiency, string> = {
  none: 'Senza competenza', half: 'Mezza competenza', full: 'Competenza', double: 'Maestria', unknown: 'Competenza non disponibile',
};

export function signed(value?: number | null): string {
  if (value == null) return '—';
  return value >= 0 ? `+${value}` : `−${Math.abs(value)}`;
}
