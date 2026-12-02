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

export const skills = [...skillEntries].sort((a, b) => a.name.localeCompare(b.name, 'it'));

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

const perception = skillEntries.find((skill) => skill.name === 'Percezione')!;
export const passivePerception = 10 + checkTotal(perception);

export const resourcePools = {
  wildShape: { name: 'Forma Selvatica', current: 1, max: 2 },
  hitDice: { name: 'Dadi Vita', current: 3, max: 5, faces: 'd8' },
  slots: [
    { name: 'Slot di livello I', level: 'I', current: 3, max: 4 },
    { name: 'Slot di livello II', level: 'II', current: 2, max: 3 },
    { name: 'Slot di livello III', level: 'III', current: 1, max: 2 },
  ],
} as const;

export const resourcePoolList = [resourcePools.wildShape, resourcePools.hitDice, ...resourcePools.slots] as const;

export const defenses = [
  { name: 'Resistenza al fuoco', value: 'Dimezza i danni', icon: 'damage-fire' },
  { name: 'Scurovisione', value: '18 m', icon: 'darkvision' },
] as const;

export const recoveries = {
  wildShapeShort: {
    title: 'Riposo breve · Forma Selvatica',
    summary: 'Recupera 1 uso speso di Forma Selvatica.',
    description: 'Al termine di un Riposo Breve recuperi un uso speso di Forma Selvatica, fino alla tua capienza.',
  },
  wildShapeLong: {
    title: 'Riposo lungo · Forma Selvatica',
    summary: 'Recupera tutti gli usi spesi di Forma Selvatica.',
    description: 'Al termine di un Riposo Lungo recuperi tutti gli usi spesi di Forma Selvatica.',
  },
  hitDiceLong: {
    title: 'Riposo lungo · Dadi Vita',
    summary: 'Recupera tutti i Dadi Vita spesi.',
    description: 'Al termine di un Riposo Lungo recuperi tutti i Dadi Vita spesi. Durante il Riposo Breve puoi spenderli per recuperare PF.',
  },
  slotsLong: {
    title: 'Riposo lungo · Slot incantesimo',
    summary: 'Recupera tutti gli slot incantesimo spesi.',
    description: 'Al termine di un Riposo Lungo recuperi tutti gli slot incantesimo spesi, di qualsiasi livello.',
  },
} as const;

export type Recovery = typeof recoveries[keyof typeof recoveries];

type DetailPart = { label: string; value: string };
type StatDetail = { description: string; parts?: DetailPart[]; source?: string };

const abilityDetails = abilities.map((ability) => [
  ability.label,
  {
    description: ability.description,
    parts: [
      { label: 'Punteggio', value: String(ability.score) },
      { label: 'Modificatore', value: signed(modifier(ability.score)) },
    ],
  },
] as const);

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
  }

  return parts;
}

const checkDetails = [...skills, ...savingThrows].map((check) => [
  check.name,
  {
    description: check.description,
    parts: [...checkParts(check), { label: 'Bonus effettivo', value: signed(checkTotal(check)) }],
    source: check.source,
  },
] as const);

const slotDetails = resourcePools.slots.map((slot) => [
  slot.name,
  {
    description: recoveries.slotsLong.description,
    parts: [{ label: 'Disponibili', value: `${slot.current} / ${slot.max}` }],
    source: 'Incantesimi del Druido · livello 5',
  },
] as const);

const recoveryDetails = Object.values(recoveries).map((recovery) => [
  recovery.title,
  { description: recovery.description },
] as const);

export const statDetails: Record<string, StatDetail> = {
  ...Object.fromEntries([...abilityDetails, ...checkDetails, ...slotDetails, ...recoveryDetails]),
  'Bonus di competenza': {
    description: 'Si aggiunge alle prove e ai tiri salvezza per cui il personaggio possiede la relativa competenza. Con Maestria, il contributo è doppio.',
    parts: [{ label: 'Bonus al livello 5', value: signed(proficiencyBonus) }],
    source: 'Progressione del personaggio',
  },
  'Percezione passiva': {
    description: 'Indica quanto il personaggio può notare senza effettuare una prova attiva di Percezione.',
    parts: [{ label: 'Valore base', value: '10' }, ...checkParts(perception), { label: 'Valore effettivo', value: String(passivePerception) }],
  },
  Taglia: {
    description: 'Una creatura di taglia Media occupa uno spazio di 1,5 m per lato durante il combattimento.',
    parts: [{ label: 'Taglia', value: 'Media' }],
    source: 'Elfa alta',
  },
  'Forma Selvatica': {
    description: 'Assumi una forma bestiale conosciuta. Un Riposo Breve recupera un uso speso, mentre un Riposo Lungo li recupera tutti.',
    parts: [{ label: 'Usi disponibili', value: `${resourcePools.wildShape.current} / ${resourcePools.wildShape.max}` }],
    source: 'Privilegio del Druido · livello 2',
  },
  'Dadi Vita': {
    description: 'Durante un Riposo Breve puoi spendere i Dadi Vita per recuperare PF. A un Riposo Lungo recuperi tutti i dadi spesi.',
    parts: [{ label: 'Dadi disponibili', value: `${resourcePools.hitDice.current} / ${resourcePools.hitDice.max} ${resourcePools.hitDice.faces}` }],
    source: 'Dadi Vita del Druido · livello 5',
  },
  'Resistenza al fuoco': {
    description: 'Dimezza i danni da fuoco subiti, arrotondando per difetto.',
    source: 'Amuleto della Brace · concessione del Dungeon Master',
  },
  Scurovisione: {
    description: 'Entro 18 m vedi in luce fioca come in luce intensa e al buio come in luce fioca. Al buio distingui solo tonalità di grigio.',
    source: 'Tratto di specie · Elfa alta',
  },
};
