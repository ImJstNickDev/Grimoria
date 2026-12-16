import type { CombatParticipant, MovementMode } from './model';

export const movementLabels: Record<MovementMode, string> = {
  walk: 'Cammino', fly: 'Volo', climb: 'Scalata', swim: 'Nuoto', burrow: 'Scavo',
};

const metric = new Intl.NumberFormat('it-IT', { maximumFractionDigits: 2 });

export function movementText(feet: number) {
  return `${metric.format(feet * .3)} m`;
}

export function parseMovement(meters: string) {
  const value = meters.trim().replace(',', '.');
  if (!/^\d+(?:\.\d+)?$/.test(value)) return undefined;
  const feet = Number(value) / .3;
  const whole = Math.round(feet);
  return whole > 0 && Math.abs(whole - feet) < 1e-8 ? whole : undefined;
}

export function currentTurnNotice(participants: readonly Pick<CombatParticipant, 'name' | 'own' | 'rowId' | 'kind' | 'turnActive'>[], row: string | null) {
  const members = participants.filter(participant => participant.turnActive ?? (row !== null && participant.rowId === row));
  if (members.some(participant => participant.own && participant.kind === 'character')) return 'È il tuo turno';
  const familiar = members.find(participant => participant.own && participant.kind === 'familiar');
  if (familiar) return 'È il turno del tuo famiglio';
  const controlled = members.find(participant => participant.own);
  if (controlled) return `È il turno di ${controlled.name}`;
  if (members.length === 1) return `Turno di ${members[0].name}`;
  return members.length > 1 ? 'Turno del gruppo' : 'Combattimento in corso';
}
