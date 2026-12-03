import type { IconName } from '../../src/ui/Icon.svelte';

export type EffectMode = 'none' | 'one' | 'many';

export type ReviewEffect = {
  id: string;
  name: string;
  source: string;
  icon: IconName;
  description: string;
  modifiers: string[];
  concentration?: boolean;
  rounds?: number;
};

const concentrating: ReviewEffect = {
  id: 'moonbeam',
  name: 'Raggio lunare',
  source: 'Magia druidica di Iria',
  icon: 'concentration',
  concentration: true,
  rounds: 3,
  description: 'Iria mantiene un raggio di luce sulla zona scelta. Le creature coinvolte devono superare un tiro salvezza su Costituzione o subire i danni radiosi del raggio.',
  modifiers: ['2d10 danni radiosi', 'Tiro salvezza su Costituzione, CD 15. Dimezza i danni in caso di successo.'],
};

const independent: ReviewEffect[] = [
  {
    id: 'guado-aspect',
    name: 'Aspetto del guardiano',
    source: 'Sigillo del guardiano del guado',
    icon: 'size',
    description: 'Il sigillo amplia la statura di Iria finché il suo potere resta attivo.',
    modifiers: ['La taglia diventa Grande.'],
  },
  {
    id: 'ember-dew',
    name: 'Protezione dalla brace',
    source: 'Rugiada di brace',
    icon: 'damage-fire',
    description: 'Prima di entrare nella fucina Iria ha bagnato il mantello con la rugiada. Finché il velo di gocce regge, il calore delle braci arriva attenuato.',
    modifiers: ['Resistenza ai danni da fuoco direttamente causati dalle braci della fucina.'],
  },
  {
    id: 'expedition-step',
    name: 'Passo della spedizione',
    source: 'Unguento del sentiero',
    icon: 'speed',
    rounds: 1,
    description: 'L’unguento applicato agli stivali rende più agevole il passo sul terreno umido e sconnesso.',
    modifiers: ['+3 m alla velocità quando attraversa il sentiero fangoso.'],
  },
  {
    id: 'guard',
    name: 'Guardia della radura',
    source: 'Talismano della radura',
    icon: 'armor',
    rounds: 4,
    description: 'Dopo aver attivato il talismano, Iria si copre con frammenti di corteccia che intercettano i proiettili lanciati dalla radura.',
    modifiers: ['+1 alla Classe Armatura contro gli attacchi a distanza da fuori della radura.'],
  },
  {
    id: 'twilight-sight',
    name: 'Occhi del crepuscolo',
    source: 'Decotto di erba lunaria',
    icon: 'darkvision',
    description: 'Per la durata del decotto, la foschia riflette qualche bagliore in più e lascia intravedere i profili dei sentieri già segnati.',
    modifiers: ['Vantaggio alle prove di Percezione visiva per trovare i segnavia nella foschia.'],
  },
  {
    id: 'root-charm',
    name: 'Radici salde',
    source: 'Benedizione della quercia',
    icon: 'feat',
    description: 'La benedizione ancora Iria al terreno solido quando una forza esterna prova a spostarla.',
    modifiers: ['Vantaggio sui tiri salvezza contro spinte, finché tocca terra.'],
  },
  {
    id: 'wind-ward',
    name: 'Schermo del vento di mezzanotte',
    source: 'Rito al Santuario della Bruma',
    icon: 'damage-cold',
    rounds: 2,
    description: 'Il rito avvolge Iria in un velo d’aria tiepida, che dura per il tratto di marcia al vento fuori dal santuario.',
    modifiers: ['Vantaggio sui tiri salvezza contro il freddo ambientale lungo il valico.'],
  },
  {
    id: 'watcher',
    name: 'Vigile sul sentiero',
    source: 'Infuso della veglia',
    icon: 'eye',
    description: 'L’infuso aiuta Iria a cogliere rumori e movimenti in lontananza durante una marcia.',
    modifiers: ['+2 alla Percezione passiva durante la marcia.'],
  },
  {
    id: 'silver-garland',
    name: 'Corona d’argento',
    source: 'Dono dello spirito del guado',
    icon: 'feat',
    description: 'Lo spirito del guado lascia un anello luminoso sopra le tempie di Iria. Il segno la aiuta a resistere agli incanti che alterano le sue intenzioni.',
    modifiers: ['Vantaggio sui tiri salvezza contro la condizione Affascinato.'],
  },
  {
    id: 'stone-tincture',
    name: 'Pelle di pietra',
    source: 'Tintura di selce',
    icon: 'armor',
    rounds: 5,
    description: 'La tintura si asciuga lasciando una sottile pellicola minerale che assorbe parte dell’impatto delle pietre smosse.',
    modifiers: ['Resistenza ai danni contundenti causati dalla frana.'],
  },
  {
    id: 'heron-feather',
    name: 'Respiro dell’airone',
    source: 'Pozione del guado',
    icon: 'speed',
    description: 'La pozione sostiene Iria mentre segue la corrente del fiume, fino al primo approdo.',
    modifiers: ['+3 m alla velocità di nuoto nella corrente del guado.'],
  },
];

export function getReviewEffects(mode: EffectMode, concentrationEnded = false): readonly ReviewEffect[] {
  if (mode === 'none') return [];
  const effects = mode === 'one' ? [concentrating] : [concentrating, ...independent];
  return concentrationEnded ? effects.filter(effect => !effect.concentration) : effects;
}

export function reviewEffectStatus(effect: ReviewEffect, combat: boolean): string {
  return combat && effect.rounds !== undefined ? `${effect.rounds} round` : 'Attivo';
}
