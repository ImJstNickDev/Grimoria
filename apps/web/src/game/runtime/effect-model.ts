import type { EffectDuration, EffectModifier, ExhaustionCause, ExhaustionExposure, ReductionProfile, ReductionTarget, RuntimeEffect } from '../effects-api';
import { abilityLabels } from '../../builder/labels.ts';
import { damageTypes, defenseKinds } from '../hp-model.ts';
import type { CompanionEffect } from './model';

export const effectModifierLabels = {
  armorClass: 'Classe Armatura', initiative: 'Iniziativa', walk: 'Velocità a piedi',
  restReduction: 'Riduzione temporanea', ...defenseKinds,
};
export const reductionTargets = {
  hpMaximum: 'PF massimi', str: 'Forza', dex: 'Destrezza', con: 'Costituzione',
  int: 'Intelligenza', wis: 'Saggezza', cha: 'Carisma',
} satisfies Record<ReductionTarget, string>;
export const reductionRestoration = {
  shortOrLong: 'Termina al riposo breve o lungo',
  long: 'Termina al riposo lungo',
  longOutsideSource: 'Termina al riposo lungo fuori dall’area della fonte',
  longAfterSourceCondition: 'Termina al riposo lungo dopo la fine della condizione associata',
  sourceConditionEnds: 'Termina insieme alla condizione associata',
  manual: 'Termina secondo i requisiti della fonte',
} satisfies Record<ReductionProfile['restoration'], string>;

export function reductionAmountBounds(profile?: ReductionProfile) {
  const min = profile?.minimumAmount ?? 1;
  const max = profile?.maximumAmount ?? 4294967295;
  const hint = profile?.maximumAmount !== undefined ? `Da ${min} a ${max}`
    : profile?.minimumAmount !== undefined ? `Almeno ${min}` : undefined;
  return {min, max, hint};
}

export function validReductionAmount(amount: number | undefined, profile?: ReductionProfile) {
  const {min, max} = reductionAmountBounds(profile);
  return amount !== undefined && Number.isSafeInteger(amount) && amount >= min && amount <= max;
}

export const exhaustionCauseLabels = {
  dehydration: 'Disidratazione', malnutrition: 'Denutrizione', suffocation: 'Soffocamento',
} satisfies Record<ExhaustionCause, string>;
export const exhaustionCauseKeys = Object.keys(exhaustionCauseLabels) as ExhaustionCause[];
export const exhaustionExposureLabels = {
  dehydration: 'Acqua insufficiente', halfWater: 'Metà dell’acqua richiesta', malnutrition: 'Privazione di cibo',
  limitedFood: 'Cibo in quantità limitata', suffocation: 'Soffocamento',
} satisfies Record<ExhaustionExposure, string>;

export function describeEffectModifier(mod: EffectModifier) {
  if (mod.kind === 'restReduction') {
    const profile = mod.profile;
    return profile
      ? `${reductionTargets[profile.stat]} −${mod.amount} · ${reductionRestoration[profile.restoration]}`
      : `Riduzione temporanea −${mod.amount}`;
  }
  if (mod.kind === 'advantage') return 'Vantaggio all’iniziativa';
  if (mod.kind === 'savingThrowAdvantage') return `Vantaggio ai tiri salvezza su ${abilityLabels[mod.ability]}`;
  if (mod.kind === 'disadvantage') return ({
    abilityCheck: 'Svantaggio alle prove di caratteristica',
    attack: 'Svantaggio ai tiri per colpire',
    dexteritySave: 'Svantaggio ai tiri salvezza su Destrezza',
    initiative: 'Svantaggio all’iniziativa',
  })[mod.scope];
  if (mod.kind === 'armorFloor') return `Classe Armatura minima · ${mod.amount}`;
  if (mod.kind === 'speed') return `Velocità ${mod.amount > 0 ? '+' : ''}${mod.amount} piedi`;
  if (mod.kind === 'speedFactor') return `Velocità · ${mod.amount}%`;
  if (mod.kind === 'speedCap') return `Velocità massima · ${mod.amount} piedi`;
  if ('amount' in mod) {
    return `${effectModifierLabels[mod.kind]} ${mod.amount > 0 ? '+' : ''}${mod.amount}${mod.kind === 'walk' ? ' piedi' : ''}`;
  }
  return `${defenseKinds[mod.kind]} · ${mod.damageType ? damageTypes[mod.damageType] : 'Tutti i tipi di danno'}`;
}

export function companionEffect(effect: RuntimeEffect): CompanionEffect {
  const ref = effect.reference;
  const modifiers = effect.modifiers.map(describeEffectModifier);
  const dice = effect.physicalRollBonus;
  if (dice) {
    const sign = dice.sign === 'subtract' ? '−' : '+';
    const labels = {
      attack: 'ai tiri per colpire', save: 'ai tiri salvezza',
      abilityCheck: 'alle prove di caratteristica', concentration: 'ai tiri per mantenere la concentrazione',
    };
    const contexts = new Intl.ListFormat('it').format(dice.scopes.map(scope => labels[scope]));
    modifiers.push(`${sign}${dice.count}d${dice.sides} ${contexts} · dado fisico${dice.consume ? " monouso" : ""}`);
  }
  return {
    id: effect.id, name: effect.exhaustionLevel ? `${effect.name} · Livello ${effect.exhaustionLevel}` : effect.name, description: effect.description, icon: 'effects',
    source: ref ? `${effect.source || [ref.packId, ref.packVersion].join(' · ')} · rev. ${ref.revision}` : 'Registrato sulla scheda',
    concentration: effect.concentration, condition: Boolean(effect.condition || effect.exhaustionLevel),
    duration: effect.duration,
    modifiers,
    ruling: effect.dependsOnConcentration ? 'Dipende dalla concentrazione.'
      : effect.endOnRest === 'shortOrLong' ? 'Termina al prossimo riposo breve o lungo.'
      : effect.endOnRest === 'long' ? 'Termina al prossimo riposo lungo.'
      : effect.exhaustionLevel ? `Livello di Esaurimento secondo le regole ${effect.edition ?? ''}.`
      : effect.qualifiedContributionSuppressed ? 'Il modificatore della fonte è già applicato da un altro effetto.'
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
