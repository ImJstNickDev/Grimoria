import type { EffectDuration, EffectModifier, RuntimeEffect } from '../effects-api';
import { damageTypes, defenseKinds } from '../hp-model.ts';
import type { CompanionEffect } from './model';

export const effectModifierLabels = {
  armorClass: 'Classe Armatura', initiative: 'Iniziativa', walk: 'Velocità a piedi', ...defenseKinds,
};

export function describeEffectModifier(mod: EffectModifier) {
  if (mod.kind === 'speed') return `Velocità +${mod.amount} piedi`;
  if (mod.kind === 'speedFactor') return `Velocità · ${mod.amount}%`;
  if (mod.kind === 'speedCap') return `Velocità massima · ${mod.amount} piedi`;
  if ('amount' in mod) {
    return `${effectModifierLabels[mod.kind]} ${mod.amount > 0 ? '+' : ''}${mod.amount}${mod.kind === 'walk' ? ' piedi' : ''}`;
  }
  return `${defenseKinds[mod.kind]} · ${mod.damageType ? damageTypes[mod.damageType] : 'Tutti i tipi di danno'}`;
}

export function companionEffect(effect: RuntimeEffect): CompanionEffect {
  const ref = effect.reference;
  return {
    id: effect.id, name: effect.name, description: effect.description, icon: 'effects',
    source: ref ? `${effect.source || [ref.packId, ref.packVersion].join(' · ')} · rev. ${ref.revision}` : 'Registrato sulla scheda',
    concentration: effect.concentration,
    duration: effect.duration,
    modifiers: effect.modifiers.map(describeEffectModifier),
    ruling: effect.qualifiedContributionSuppressed ? 'Il modificatore della fonte è già applicato da un altro effetto.'
      : effect.qualified ? 'Regola qualificata dalla fonte. Le altre regole si risolvono al tavolo.'
      : effect.declaredModifiers.length ? 'Modificatori dichiarati dal Dungeon Master. Le altre regole si risolvono al tavolo.'
      : 'Risoluzione al tavolo',
  };
}

export function effectDurationLabel(duration?: EffectDuration) {
  if (duration?.status !== 'counting') return {label: 'Attivo', expiring: false};
  if (duration.roundsRemaining === 1) return {label: 'Ultimo round', expiring: true};
  return {label: `${duration.roundsRemaining} round`, expiring: false};
}
