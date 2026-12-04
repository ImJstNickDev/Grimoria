import { campaignPath } from '../campaigns/api';
import { api } from '../ui/api';
import type { EntryRef } from './api';

export const hitDiceTypes = ['d6', 'd8', 'd10', 'd12'] as const;
export type HitDie = typeof hitDiceTypes[number];
export type TranscribedProficiencyRank = 'none' | 'half' | 'proficient' | 'expertise';

type TranscribedResource = {
  id: string;
  key?: string;
  kind: 'spellSlot' | 'pactSlot' | 'hitDie' | 'custom';
  die?: HitDie;
  name?: string;
  slotLevel?: number;
  current: number;
  maximum: number;
};

type TranscribedEffect = {
  id: string;
  name: string;
  description: string;
  reference?: EntryRef;
};

export type TranscribedItem = TranscribedEffect & { quantity: number };

type TranscribedAbility = 'strength' | 'dexterity' | 'constitution' | 'intelligence' | 'wisdom' | 'charisma';

export type Transcription = {
  level: number;
  abilityScores?: Record<TranscribedAbility, number>;
  proficiencyRanks?: Partial<Record<string, TranscribedProficiencyRank>>;
  hitPoints: { current: number; maximum: number; temporary: number };
  resources: TranscribedResource[];
  coins: { cp: number; sp: number; ep: number; gp: number; pp: number };
  items: TranscribedItem[];
  effects: TranscribedEffect[];
  corrections: { id: string; label: string; value: string }[];
  references: EntryRef[];
};

export function newTranscription(): Transcription {
  return {
    level: 1,
    hitPoints: { current: 1, maximum: 1, temporary: 0 },
    resources: [],
    coins: { cp: 0, sp: 0, ep: 0, gp: 0, pp: 0 },
    items: [],
    effects: [],
    corrections: [],
    references: [],
  };
}

export function saveTranscribedDefinition(
  campaignId: string,
  characterId: string,
  itemId: string,
  signal?: AbortSignal,
) {
  const characterPath = `${campaignPath(campaignId)}/characters/${encodeURIComponent(characterId)}`;
  return api<{ reference: EntryRef & { releaseId: string }; created: boolean }>(
    `${characterPath}/transcription/items/${encodeURIComponent(itemId)}/definition`,
    { method: 'POST', body: {}, signal },
  );
}
