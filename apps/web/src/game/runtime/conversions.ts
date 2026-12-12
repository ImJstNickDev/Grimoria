import { referenceKey } from '../../builder/references.ts';
import type { DeclaredConversionRequest, RuntimeConversion } from '../runtime-api';

export function conversionKey(conversion: RuntimeConversion) {
  return JSON.stringify([referenceKey(conversion.source), conversion.id, conversion.fromResourceId,
    conversion.toResourceId, conversion.id === 'declared' ? conversion.optionId : null]);
}

export function needsConversionAttestation(conversion: RuntimeConversion) {
  if (conversion.expectedTurn) return false;
  return conversion.id === 'declared' ? conversion.requiresTurnAttestation === true : conversion.id === 'slotToWildShape';
}

export function conversionAmounts(conversion: RuntimeConversion) {
  return conversion.id === 'declared' ? conversion.amounts : {
    spend: 1, grant: 1, increasesCapacity: conversion.id === 'wildShapeToSlot',
  };
}

export function conversionCadence(conversion: RuntimeConversion) {
  if (conversion.id === 'slotToWildShape' || conversion.id === 'declared' && conversion.frequency === 'onceOnOwnTurn') {
    return 'Una volta durante il tuo turno';
  }
  if (conversion.id === 'wildShapeToSlot' || conversion.id === 'declared' && conversion.frequency === 'oncePerLongRest') {
    return 'Una volta tra due riposi lunghi';
  }
  return '';
}

export function declaredConversionRequest(conversion: Extract<RuntimeConversion, {id: 'declared'}>, confirmed: boolean): DeclaredConversionRequest {
  return {
    source: conversion.source, optionId: conversion.optionId, fromResourceId: conversion.fromResourceId,
    toResourceId: conversion.toResourceId, expectedTurn: conversion.expectedTurn,
    confirmTurn: needsConversionAttestation(conversion) && confirmed,
  };
}
