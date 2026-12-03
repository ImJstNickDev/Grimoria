import type { IconName } from '../../src/ui/Icon.svelte';
import type { Detail } from './capabilities';
import type { ReviewEffect } from './effects-fixture';
import { abilities, modifier, signed } from './fixture.ts';

const sizeNames = {
  XS: 'Minuscola',
  S: 'Piccola',
  M: 'Media',
  L: 'Grande',
  XL: 'Enorme',
  XXL: 'Mastodontica',
} as const;

type SizeCode = keyof typeof sizeNames;
type MetricEffect = Pick<ReviewEffect, 'id' | 'name' | 'source'>;

export type HeaderMetric = {
  icon: IconName;
  label: string;
  title: string;
  value: string;
  unit?: string;
  detail: Detail;
};

function sizeText(code: SizeCode): string {
  return `${code} — ${sizeNames[code]}`;
}

function effectLabel(effect: MetricEffect): string {
  return `${effect.name} · ${effect.source}`;
}

export function headerMetricDetails(metrics: readonly HeaderMetric[]): Record<string, Detail> {
  return Object.fromEntries(metrics.map(metric => [metric.title, metric.detail]));
}

export function getHeaderMetrics(effects: readonly MetricEffect[] = [], down = false): HeaderMetric[] {
  const dexterity = abilities.find(ability => ability.code === 'DES')!;
  const dexterityModifier = modifier(dexterity.score);
  const armorBase = 12;
  const shieldBonus = 2;
  const armor = armorBase + dexterityModifier + shieldBonus;
  const guard = effects.find(effect => effect.id === 'guard');
  const guardBonus = 1;

  const initiativeBase = 0;
  const initiative = initiativeBase + dexterityModifier;
  const speedBase = 9;
  const speed = down ? 0 : speedBase;
  const expedition = effects.find(effect => effect.id === 'expedition-step');
  const swim = effects.find(effect => effect.id === 'heron-feather');
  const expeditionBonus = 3;
  const swimBonus = 3;

  const baseSize: SizeCode = 'M';
  const sizeEffect = effects.find(effect => effect.id === 'guado-aspect');
  const size: SizeCode = sizeEffect ? 'L' : baseSize;

  return [
    {
      icon: 'armor',
      label: 'CLASSE ARMATURA',
      title: 'Classe Armatura',
      value: String(armor),
      detail: {
        description: 'Un attacco deve raggiungere o superare la Classe Armatura applicabile per colpire Iria.',
        parts: [
          { label: 'CA effettiva', value: String(armor) },
          { label: 'Base · Corazza di cuoio rinforzato', value: String(armorBase) },
          { label: `Destrezza · punteggio ${dexterity.score}`, value: signed(dexterityModifier) },
          { label: 'Scudo equipaggiato', value: signed(shieldBonus) },
          ...(guard ? [{
            label: effectLabel(guard),
            value: `${signed(guardBonus)} → CA ${armor + guardBonus} contro attacchi a distanza da fuori della radura`,
          }] : []),
        ],
      },
    },
    {
      icon: 'initiative',
      label: 'INIZIATIVA',
      title: 'Iniziativa',
      value: signed(initiative),
      detail: {
        description: 'Somma il bonus effettivo al d20 quando il tavolo determina l’ordine dei turni.',
        parts: [
          { label: 'Bonus effettivo', value: signed(initiative) },
          { label: 'Base · prova di Destrezza', value: signed(initiativeBase) },
          { label: `Destrezza · punteggio ${dexterity.score}`, value: signed(dexterityModifier) },
        ],
      },
    },
    {
      icon: 'speed',
      label: 'VELOCITÀ',
      title: 'Velocità',
      value: String(speed),
      unit: 'm',
      detail: {
        description: 'Distanza percorribile sul terreno con il movimento ordinario in un turno.',
        parts: [
          { label: 'Velocità effettiva', value: `${speed} m` },
          { label: 'Base · specie Elfa alta', value: `${speedBase} m` },
          ...(down ? [{ label: 'Condizione · priva di sensi a 0 PF', value: 'Movimento sospeso' }] : []),
          ...(expedition ? [{
            label: effectLabel(expedition),
            value: down
              ? `${signed(expeditionBonus)} m sul sentiero fangoso · sospeso`
              : `${signed(expeditionBonus)} m → ${speed + expeditionBonus} m sul sentiero fangoso`,
          }] : []),
          ...(swim ? [{
            label: effectLabel(swim),
            value: `${signed(swimBonus)} m al nuoto nella corrente del guado${down ? ' · sospeso' : ''}`,
          }] : []),
        ],
      },
    },
    {
      icon: 'size',
      label: 'Taglia',
      title: 'Taglia',
      value: size,
      unit: sizeNames[size],
      detail: {
        description: 'La categoria di taglia determina lo spazio occupato da Iria e conta per manovre come afferrare o spingere.',
        parts: [
          { label: 'Taglia effettiva', value: sizeText(size) },
          { label: 'Base · specie Elfa alta', value: sizeText(baseSize) },
          ...(sizeEffect ? [{
            label: `Sostituzione · ${sizeEffect.name}`,
            value: `${sizeText(size)} · ${sizeEffect.source}`,
          }] : []),
        ],
      },
    },
  ];
}
