import type { ReviewEffect } from './effects-fixture';

export type Proficiency = 'none' | 'half' | 'full' | 'double';

export const proficiencyLabels: Record<Proficiency, string> = {
  none: 'Senza competenza',
  half: 'Mezza competenza',
  full: 'Competenza',
  double: 'Maestria',
};

export const proficiencyBonus = 3;

export const abilities = [
  { code: 'FOR', label: 'Forza', score: 10, description: 'Misura la potenza fisica.' },
  { code: 'DES', label: 'Destrezza', score: 14, description: 'Misura agilità, riflessi ed equilibrio.' },
  { code: 'COS', label: 'Costituzione', score: 14, description: 'Misura resistenza fisica e vitalità.' },
  { code: 'INT', label: 'Intelligenza', score: 12, description: 'Misura ragionamento e capacità di ricordare informazioni.' },
  { code: 'SAG', label: 'Saggezza', score: 18, description: 'Misura intuito e consapevolezza di ciò che ti circonda.' },
  { code: 'CAR', label: 'Carisma', score: 8, description: 'Misura presenza e capacità di influenzare gli altri.' },
] as const;

export type Ability = typeof abilities[number];
type AbilityCode = Ability['code'];

export type CheckStat = {
  name: string;
  ability: AbilityCode;
  description: string;
  proficiency?: Proficiency;
  source?: string;
};

const skillEntries: CheckStat[] = [
  { name: 'Acrobazia', ability: 'DES', description: 'Mantenere l’equilibrio o compiere un movimento acrobatico.' },
  { name: 'Addestrare Animali', ability: 'SAG', description: 'Calmare un animale, comprenderne le intenzioni o controllare una cavalcatura.' },
  { name: 'Arcano', ability: 'INT', description: 'Ricordare informazioni su magia, incantesimi e piani di esistenza.' },
  { name: 'Atletica', ability: 'FOR', description: 'Scalare, saltare, nuotare o affrontare uno sforzo fisico.' },
  { name: 'Furtività', ability: 'DES', description: 'Muoversi in silenzio o sfuggire all’attenzione.', proficiency: 'full', source: 'Background Guida' },
  { name: 'Indagare', ability: 'INT', description: 'Esaminare indizi e ricavarne conclusioni.', proficiency: 'full', source: 'Talento Esperto di Abilità' },
  { name: 'Inganno', ability: 'CAR', description: 'Celare le proprie intenzioni o indurre qualcuno a credere a una menzogna.' },
  { name: 'Intimidire', ability: 'CAR', description: 'Influenzare qualcuno mediante minacce o una dimostrazione di forza.' },
  { name: 'Intrattenere', ability: 'CAR', description: 'Coinvolgere un pubblico con una rappresentazione artistica.' },
  { name: 'Intuizione', ability: 'SAG', description: 'Leggere intenzioni e stati d’animo di una creatura.', proficiency: 'full', source: 'Sensi Acuti · Elfa alta' },
  { name: 'Medicina', ability: 'SAG', description: 'Diagnosticare una malattia o soccorrere una creatura ferita.' },
  { name: 'Natura', ability: 'INT', description: 'Ricordare informazioni su terreno, flora, fauna e fenomeni naturali.', proficiency: 'full', source: 'Druido' },
  { name: 'Percezione', ability: 'SAG', description: 'Notare presenze, suoni o dettagli nell’ambiente.', proficiency: 'double', source: 'Competenza da Druido · Maestria dal talento Esperto di Abilità' },
  { name: 'Persuasione', ability: 'CAR', description: 'Convincere qualcuno con argomenti, tatto o buone maniere.' },
  { name: 'Rapidità di Mano', ability: 'DES', description: 'Manipolare o nascondere piccoli oggetti con destrezza.' },
  { name: 'Religione', ability: 'INT', description: 'Ricordare informazioni su divinità, riti e tradizioni religiose.' },
  { name: 'Sopravvivenza', ability: 'SAG', description: 'Seguire tracce, orientarsi o riconoscere pericoli naturali.', proficiency: 'full', source: 'Background Guida' },
  { name: 'Storia', ability: 'INT', description: 'Ricordare eventi, popoli e personaggi del passato.' },
];

const skills = [...skillEntries].sort((a, b) => a.name.localeCompare(b.name, 'it'));
const multiclassSkills = skills.map((skill): CheckStat => {
  if (skill.name === 'Percezione') return { ...skill, proficiency: 'full', source: 'Druido · competenza iniziale' };
  if (skill.name === 'Indagare') return { ...skill, proficiency: 'none', source: undefined };
  return skill;
});

const savingThrowDescriptions: Record<AbilityCode, string> = {
  FOR: 'Resistere a una forza che ti spinge, ti trascina o ti trattiene.',
  DES: 'Evitare un pericolo con un movimento rapido.',
  COS: 'Sopportare una minaccia che mette alla prova la tua resistenza fisica.',
  INT: 'Riconoscere o contrastare un effetto che agisce sul ragionamento.',
  SAG: 'Resistere a un effetto che agisce sulla volontà o sulla percezione.',
  CAR: 'Conservare il controllo della tua identità o presenza.',
};

export const savingThrows: CheckStat[] = abilities.map((ability) => {
  const trained = ability.code === 'INT' || ability.code === 'SAG';
  return {
    name: `Tiro salvezza di ${ability.label}`,
    ability: ability.code,
    description: savingThrowDescriptions[ability.code],
    proficiency: trained ? 'full' : 'none',
    source: trained ? 'Druido' : undefined,
  };
});

export function modifier(score: number): number {
  return Math.floor((score - 10) / 2);
}

export function signed(value: number): string {
  return value >= 0 ? `+${value}` : `−${Math.abs(value)}`;
}

function proficiencyContribution(proficiency: Proficiency = 'none'): number {
  const contributions: Record<Proficiency, number> = {
    none: 0,
    half: Math.floor(proficiencyBonus / 2),
    full: proficiencyBonus,
    double: proficiencyBonus * 2,
  };

  return contributions[proficiency];
}

function governingAbility(check: CheckStat): Ability {
  return abilities.find((ability) => ability.code === check.ability)!;
}

export function checkTotal(check: CheckStat): number {
  return modifier(governingAbility(check).score) + proficiencyContribution(check.proficiency);
}

const passivePerceptionBase = 10;
const passiveAdvantageBonus = 5;

export function getStatChecks(multiclass = false) {
  const sheetSkills = multiclass ? multiclassSkills : skills;
  const perception = sheetSkills.find((skill) => skill.name === 'Percezione')!;
  return { skills: sheetSkills, perception, passivePerception: passivePerceptionBase + checkTotal(perception) };
}

type DetailPart = { label: string; value: string };
type StatDetail = { description: string; parts?: DetailPart[]; source?: string };
const sheetSource = 'Scheda sintetica di Iria Valcorvo · rev. 1';

const abilityDetails = abilities.map((ability): [string, StatDetail] => [
  ability.label,
  {
    description: ability.description,
    parts: [
      { label: 'Punteggio', value: String(ability.score) },
      { label: 'Modificatore', value: signed(modifier(ability.score)) },
      { label: 'Calcolo', value: '(punteggio − 10) ÷ 2, arrotondato per difetto' },
    ],
    source: sheetSource,
  },
]);

function checkParts(check: CheckStat): DetailPart[] {
  const ability = governingAbility(check);
  const parts: DetailPart[] = [{ label: ability.label, value: signed(modifier(ability.score)) }];

  switch (check.proficiency) {
    case 'half':
      parts.push({ label: 'Mezza competenza', value: signed(proficiencyContribution('half')) });
      break;
    case 'full':
      parts.push({ label: 'Competenza', value: signed(proficiencyBonus) });
      break;
    case 'double':
      parts.push(
        { label: 'Competenza', value: signed(proficiencyBonus) },
        { label: 'Maestria', value: signed(proficiencyBonus) },
      );
      break;
    default:
      parts.push({ label: 'Senza competenza', value: signed(0) });
  }

  return parts;
}

export function getStatDetails(multiclass = false, effects: readonly ReviewEffect[] = []): Record<string, StatDetail> {
  const { skills: sheetSkills, perception, passivePerception } = getStatChecks(multiclass);
  const effectsById = new Map(effects.map((effect) => [effect.id, effect]));
  const details: Record<string, StatDetail> = Object.fromEntries(abilityDetails);

  function conditionalParts(...ids: string[]): DetailPart[] {
    const parts: DetailPart[] = [];
    for (const id of ids) {
      const effect = effectsById.get(id);
      if (effect) parts.push({
        label: `${effect.name} · ${effect.source}`,
        value: effect.modifiers.join(' '),
      });
    }
    return parts;
  }

  for (const check of sheetSkills) {
    details[check.name] = {
      description: check.description,
      parts: [
        ...checkParts(check),
        { label: 'Bonus effettivo', value: signed(checkTotal(check)) },
        ...(check === perception ? conditionalParts('twilight-sight') : []),
      ],
      source: check.source ? `${check.source} · ${sheetSource}` : sheetSource,
    };
  }

  for (const check of savingThrows) {
    const effectIds = ['silver-garland'];
    if (check.ability === 'FOR') effectIds.push('root-charm');
    if (check.ability === 'COS') effectIds.push('wind-ward');
    details[check.name] = {
      description: check.description,
      parts: [
        ...checkParts(check),
        { label: 'Bonus effettivo', value: signed(checkTotal(check)) },
        ...conditionalParts(...effectIds),
      ],
      source: check.source ? `${check.source} · competenza iniziale · ${sheetSource}` : sheetSource,
    };
  }

  details['Bonus di competenza'] = {
    description: 'Si aggiunge alle prove e ai tiri salvezza per cui il personaggio possiede la relativa competenza. Con Maestria, il contributo è doppio.',
    parts: [{ label: 'Bonus al livello 5', value: signed(proficiencyBonus) }],
    source: `Progressione del personaggio · ${sheetSource}`,
  };

  details['Percezione passiva'] = {
    source: details.Percezione.source,
    description: 'Indica quanto il personaggio può notare senza effettuare una prova attiva di Percezione.',
    parts: [
      { label: 'Valore base', value: String(passivePerceptionBase) },
      ...checkParts(perception),
      { label: 'Valore effettivo', value: String(passivePerception) },
      ...conditionalParts('watcher'),
      ...conditionalParts('twilight-sight').map((part) => ({
        ...part,
        value: `${part.value} Quando il vantaggio si applica e si usa la Percezione passiva, il valore passivo aumenta di ${passiveAdvantageBonus}.`,
      })),
    ],
  };
  return details;
}
