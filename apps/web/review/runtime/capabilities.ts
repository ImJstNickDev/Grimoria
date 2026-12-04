import type { IconName } from '../../src/ui/Icon.svelte';

import { favoriteAttackParts, findAttackFavorite, offensiveTrait } from './favorites';

export type Rest = 'short' | 'long';
export type Detail = {
  description: string;
  source?: string;
  parts?: { label: string; value: string }[];
};

export type Pool = Detail & {
  name: string;
  current: number;
  max: number;
  kind: 'ability' | 'die' | 'slot' | 'pact' | 'conversion';
  rest: Rest[];
  faces?: 'd8' | 'd10';
  level?: 'I' | 'II' | 'III';
};

type Entry = Detail & {
  name: string;
  source: string;
  summary: string;
  icon: IconName;
};

type CapabilityGroup = { label: string; entries: Entry[] };

export const shapeConversionKey = 'Conversione in slot';

export const restNames: Record<Rest, string> = { short: 'Riposo breve', long: 'Riposo lungo' };

const wildShape: Pool = {
  name: 'Forma Selvatica', current: 1, max: 2, kind: 'ability', rest: ['short', 'long'],
  source: 'Druido · livello 2',
  description: 'Iria assume una forma bestiale che conosce. Recupera un uso speso dopo un riposo breve e tutti gli usi dopo un riposo lungo.',
};

const secondWind: Pool = {
  name: 'Secondo Fiato', current: 1, max: 2, kind: 'ability', rest: ['short', 'long'],
  source: 'Guerriero · livello 1',
  description: 'Iria può riprendere fiato con un’azione bonus e recuperare 1d10 + 1 PF. Un riposo breve ripristina un uso speso, uno lungo li ripristina tutti.',
};

const feyStep: Pool = {
  name: 'Passo Velato', current: 0, max: 1, kind: 'ability', rest: ['long'],
  source: 'Lignaggio · Elfa alta',
  description: 'Il lignaggio consente a Iria un lancio gratuito di Passo Velato. Può recuperare questo uso con un riposo lungo.',
};

const mark: Pool = {
  name: 'Segni del sentiero', current: 9, max: 14, kind: 'ability', rest: ['long'],
  source: 'Le Terre di Bruma · capacità homebrew',
  description: 'Iria conserva segni di gesso incantati per marcare un confine, indicare un guado o lasciare un richiamo agli altri esploratori. Un riposo lungo ripristina i segni spesi.',
};

export function classSummary(multiclass: boolean): string {
  return multiclass ? 'Druido 3 / Guerriero 1 / Warlock 1' : 'Druido 5 · Circolo della Luna';
}

export function capabilityPools(multiclass: boolean, many = false): Pool[] {
  const druidMagic = `Druido · livello ${multiclass ? 3 : 5}`;
  const standardSlots: Pool[] = [
    {
      name: 'Slot di livello I', level: 'I', current: 3, max: 4, kind: 'slot', rest: ['long'],
      source: druidMagic,
      description: 'Riserva di slot ordinari di 1° livello. Un riposo lungo ripristina gli slot spesi.',
    },
    {
      name: 'Slot di livello II', level: 'II', current: multiclass ? 1 : 2, max: multiclass ? 2 : 3,
      kind: 'slot', rest: ['long'], source: druidMagic,
      description: 'Riserva di slot ordinari di 2° livello. Un riposo lungo ripristina gli slot spesi.',
    },
  ];
  if (!multiclass) standardSlots.push({
    name: 'Slot di livello III', level: 'III', current: 1, max: 2, kind: 'slot', rest: ['long'],
    source: druidMagic,
    description: 'Riserva di slot ordinari di 3° livello. Un riposo lungo ripristina gli slot spesi.',
  });

  const lifeDice: Pool[] = [{
    name: multiclass ? 'Dadi Vita d8' : 'Dadi Vita', current: multiclass ? 2 : 3, max: multiclass ? 4 : 5,
    faces: 'd8', kind: 'die', rest: ['long'],
    source: multiclass ? 'Druido 3 + Warlock 1' : 'Druido · livello 5',
    description: 'Durante un riposo breve Iria può spendere un d8 e aggiungere il modificatore di Costituzione ai PF recuperati. Il riposo lungo ripristina i dadi spesi.',
  }];
  if (multiclass) lifeDice.push({
    name: 'Dadi Vita d10', current: 1, max: 1, faces: 'd10', kind: 'die', rest: ['long'],
    source: 'Guerriero · livello 1',
    description: 'Durante un riposo breve Iria può spendere un d10 e aggiungere il modificatore di Costituzione ai PF recuperati. Il riposo lungo ripristina i dadi spesi.',
  });

  const pact: Pool[] = multiclass ? [{
    name: 'Slot del Patto di livello I', level: 'I', current: 0, max: 1, kind: 'pact', rest: ['short', 'long'],
    source: 'Magia del Patto · Warlock 1',
    description: 'Slot di 1° livello della Magia del Patto. Si ricarica al termine di un riposo breve o lungo e mantiene il proprio saldo.',
  }] : [];
  const conversion: Pool[] = multiclass ? [] : [{
    name: shapeConversionKey, current: 1, max: 1, kind: 'conversion', rest: ['long'],
    source: 'Rinascita Selvatica · Druido 5',
    description: 'Una volta tra due riposi lunghi, scambia un uso di Forma Selvatica per ripristinare uno slot ordinario di 1° livello.',
  }];
  return [wildShape, ...(multiclass ? [secondWind] : []), feyStep, ...(many ? [mark] : []), ...lifeDice, ...standardSlots, ...pact, ...conversion];
}

function poolEntry(pool: Pool, icon: IconName, summary: string): Entry {
  return { ...pool, icon, summary, source: pool.source ?? '' };
}

export function capabilityGroups(multiclass: boolean, many: boolean): CapabilityGroup[] {
  const classEntries = [
    poolEntry(wildShape, 'wild-shape', 'Assumi una forma bestiale conosciuta.'),
    {
      name: 'Forme del Circolo', source: 'Circolo della Luna · Druido 3', icon: 'rest-long' as const,
      summary: 'Il Circolo della Luna rafforza le tue trasformazioni.',
      description: 'Trasformarsi con Forma Selvatica permette a Iria di scegliere forme più robuste, con difese e punti ferita temporanei determinati dal suo livello da Druido.',
    },
  ];
  if (multiclass) classEntries.push(
    poolEntry(secondWind, 'heart', 'Riprendi fiato e recupera punti ferita.'),
    {
      name: 'Maestria nelle armi', source: 'Guerriero · livello 1', icon: 'mastery',
      summary: 'Sblocchi la proprietà di maestria delle armi che hai scelto.',
      description: 'Iria ha studiato due armi. Con il bastone ferrato può tentare di far cadere l’avversario prono, secondo la maestria riportata in Inventario.',
    },
    {
      name: 'Invocazione Occulta', source: 'Warlock · livello 1', icon: 'spell-slot',
      summary: 'Una formula stipulata con il Patto segue l’arma che evochi.',
      description: 'Il Patto della Lama permette a Iria di legarsi a un’arma da mischia e usarla come tramite della sua magia.',
    },
  );
  else classEntries.push({
    name: 'Rinascita Selvatica', source: 'Druido · livello 5', icon: 'refresh-cw',
    summary: 'Converti gli usi di Forma Selvatica e gli slot secondo il privilegio.',
    description: 'Quando Iria resta senza Forma Selvatica può consumare uno slot per recuperare un uso. Una volta per riposo lungo può anche scambiare un uso di Forma Selvatica per uno slot ordinario di 1° livello.',
  });
  return [
    { label: 'Classe e sottoclasse', entries: classEntries },
    { label: 'Specie e lignaggio', entries: [
      { name: 'Retaggio Fatato', source: 'Specie · Elfa', icon: 'feat',
        summary: 'Vantaggio per evitare o interrompere l’affascinamento.',
        description: 'L’eredità fatata di Iria la aiuta nei tiri salvezza per evitare o terminare la condizione Affascinato.' },
      { name: 'Scurovisione', source: 'Specie · Elfa', icon: 'darkvision',
        summary: 'Visione al buio entro 18 m.',
        description: 'Iria distingue forme e contorni nell’oscurità entro 18 metri e vede i colori come gradazioni di grigio.' },
      poolEntry(feyStep, 'spell-slot', 'Ti sposti in un punto libero che riesci a vedere.'),
    ] },
    { label: 'Talenti', entries: [{
      name: multiclass ? 'Iniziato alla Magia' : 'Esperto di Abilità',
      source: multiclass ? 'Talento di origine · Guida' : 'Talento · Druido 4', icon: 'feat',
      summary: multiclass ? 'Il tuo addestramento da Guida comprende formule druidiche.' : 'Ottieni la maestria in Percezione e la competenza in Indagare.',
      description: multiclass ? 'Iria ha imparato due trucchetti da Druido e una formula di 1° livello che può usare una volta gratuitamente tra due riposi lunghi.' : 'Per le prove di Percezione Iria applica due volte il bonus di competenza. Ha inoltre acquisito competenza in Indagare.',
    }] },
    { label: 'Altre fonti', entries: [
      offensiveTrait,
      { name: 'Resistenza al tagliente', source: 'Decisione del Dungeon Master', icon: 'damage-slashing',
        summary: 'Si applica solo se confermata al tavolo.',
        description: 'Il Dungeon Master decide se la resistenza si applica al colpo. Se l’applicabilità resta da stabilire, inserisci nei PF il danno finale concordato al tavolo.',
        parts: [{ label: 'Tipo di danno', value: 'Tagliente' }, { label: 'Condizione', value: 'Conferma per il singolo colpo' }] },
      { name: 'Sentieri della Bruma', source: 'Campagna · Le Terre di Bruma', icon: 'map',
        summary: 'Sai orientarti tra i vecchi argini, anche quando sale la nebbia.',
        description: 'A Iria basta intravedere un segno fluviale per ritrovare i camminamenti che usavano le guide prima della piena.' },
      ...(many ? [
        poolEntry(mark, 'feat', 'Marca un guado o lascia una traccia per il gruppo.'),
        { name: 'Memoria delle rive', source: 'Campagna · Le Terre di Bruma', icon: 'book-open' as const,
          summary: 'Riconosci gli antichi toponimi sulle carte fluviali.',
          description: 'Iria conserva una carta annotata con i nomi dei moli e dei traghetti scomparsi dopo la piena.' },
        { name: 'Custode delle lanterne', source: 'Background · Guida', icon: 'damage-fire' as const,
          summary: 'Conosci i segnali che indicano un rifugio lungo gli argini.',
          description: 'Quando Iria avvista una lanterna alle finestre, sa riconoscere la sequenza di luci usata dalle vecchie guide per segnalare un riparo.' },
        { name: 'Osservatrice dei migratori', source: 'Campagna · Le Terre di Bruma', icon: 'darkvision' as const,
          summary: 'Leggi i cambiamenti del vento dal volo degli uccelli.',
          description: 'Alle prime luci Iria osserva la direzione degli stormi per capire quali tratti di argine sono riparati dal vento.' },
      ] : []),
    ] },
  ];
}

export type Spell = Entry & { level: 0 | 1 | 2 | 3; feature: string; pact?: boolean; druidFive?: boolean };
const spellCatalog = 'Incanti di Bruma · rev. 1';

export const spells: Spell[] = [
  { name: 'Frusta di Spine', level: 0, source: 'Druido', feature: 'Attacco · 9 m', icon: 'spell-slot', summary: 'Una frusta vegetale colpisce e può trascinare il bersaglio.', description: 'Iria colpisce da lontano con un tralcio irto di spine. Contro un bersaglio abbastanza piccolo, può trascinarlo verso di sé.', parts: [{ label: 'Lancio', value: 'Azione' }, { label: 'Gittata', value: '9 m' }] },
  { name: 'Bagliore Stellare', level: 0, source: 'Circolo della Luna', feature: 'Attacco · 18 m', icon: 'damage-radiant', summary: 'Una scintilla colpisce e svela il bersaglio.', description: 'Un frammento di luce stellare raggiunge una creatura e la rende più facile da vedere per un breve tempo.', parts: [{ label: 'Lancio', value: 'Azione' }, { label: 'Gittata', value: '18 m' }] },
  { name: 'Deflagrazione Occulta', level: 0, source: 'Warlock', feature: 'Attacco · 36 m', icon: 'damage-force', pact: true, summary: 'Scariche del Patto infliggono danni da forza.', description: 'Iria dirige due scariche di forza verso una o più creature. Ciascuna richiede un tiro per colpire.', parts: [{ label: 'Lancio', value: 'Azione' }, { label: 'Gittata', value: '36 m' }] },
  { name: 'Cura Ferite', level: 1, source: 'Circolo della Luna', feature: 'Guarigione · Contatto', icon: 'heart', summary: 'Il tuo tocco restituisce punti ferita.', description: 'La magia di Iria restituisce punti ferita a una creatura che riesce a toccare.', parts: [{ label: 'Lancio', value: 'Azione' }, { label: 'Gittata', value: 'Contatto' }] },
  { name: 'Intralciare', level: 1, source: 'Druido', feature: 'Concentrazione · 27 m', icon: 'concentration', summary: 'Radici e rampicanti intralciano un’area.', description: 'Una rete di piante invade il terreno. Le creature intrappolate devono liberarsi per muoversi attraverso le radici.', parts: [{ label: 'Durata', value: 'Concentrazione' }, { label: 'Gittata', value: '27 m' }] },
  { name: 'Sortilegio', level: 1, source: 'Warlock', feature: 'Concentrazione · 27 m', icon: 'concentration', pact: true, summary: 'Marchi il bersaglio con una maledizione del Patto.', description: 'Finché mantiene la concentrazione, Iria può infliggere danni necrotici aggiuntivi al bersaglio con i propri attacchi.', parts: [{ label: 'Durata', value: 'Concentrazione' }, { label: 'Gittata', value: '27 m' }] },
  { name: 'Raggio lunare', level: 2, source: 'Circolo della Luna', feature: 'Concentrazione · 36 m', icon: 'concentration', summary: 'Un raggio d’argento investe un’area.', description: 'Iria concentra il chiaro di luna in un cilindro. La luce radiante ferisce le creature che vi si trovano al momento previsto dalla magia.', parts: [{ label: 'Durata', value: 'Concentrazione' }, { label: 'Gittata', value: '36 m' }] },
  { name: 'Passo Velato', level: 2, source: 'Lignaggio · Elfa alta', feature: 'Teletrasporto · 9 m', icon: 'initiative', summary: 'Ti sposti in un punto libero che riesci a vedere.', description: 'Iria scompare nella foschia e riappare entro 9 metri. Il lignaggio le concede un uso gratuito per riposo lungo.', parts: [{ label: 'Lancio', value: 'Azione bonus' }, { label: 'Gittata', value: 'Personale' }] },
  { name: 'Evoca Animali', level: 3, source: 'Circolo della Luna', feature: 'Concentrazione · 18 m', icon: 'wild-shape', druidFive: true, summary: 'Un branco di spiriti converge in un punto del campo.', description: 'Iria convoca spiriti con sembianze animali. Il branco minaccia chi si avvicina al punto in cui gli spiriti si raccolgono.', parts: [{ label: 'Durata', value: 'Concentrazione' }, { label: 'Gittata', value: '18 m' }] },
];

export const inventory: Entry[] = [
  { name: 'Bastone ferrato', source: 'Equipaggiamento · Arma semplice', icon: 'mastery', summary: '1d6 contundenti · Versatile (1d8)', description: 'Il ferro ribattuto sul legno protegge il bastone e ne rinforza le estremità.', parts: [{ label: 'Quantità', value: '1' }, { label: 'A colpire', value: '+3' }, { label: 'Danno', value: '1d6 contundenti' }, { label: 'Versatile', value: '1d8 a due mani' }] },
  { name: 'Corazza di cuoio rinforzato', source: 'Equipaggiamento · Armatura leggera', icon: 'armor', summary: 'CA base 12 + Destrezza', description: 'Cuoio flessibile, rinforzato lungo le spalle. Iria indossa la corazza durante le escursioni.', parts: [{ label: 'Quantità', value: '1' }, { label: 'Classe Armatura', value: '12 + DES' }] },
  { name: 'Scudo', source: 'Equipaggiamento · Scudo', icon: 'proficiency', summary: '+2 alla Classe Armatura', description: 'Uno scudo rotondo in legno, rivestito da una lamina opaca. Il bordo porta l’incisione del simbolo della sua guida.', parts: [{ label: 'Quantità', value: '1' }, { label: 'Classe Armatura', value: '+2' }] },
  { name: 'Amuleto della Brace', source: 'Equipaggiamento · Oggetto magico', icon: 'damage-fire', summary: 'In sintonia · Resistenza al fuoco', description: 'Una scheggia di brace resta accesa sotto la pietra scura. Mentre l’amuleto è indossato e in sintonia, Iria dimezza i danni da fuoco subiti.', parts: [{ label: 'Quantità', value: '1' }, { label: 'Sintonia', value: 'Attiva' }, { label: 'Difesa conferita', value: 'Resistenza al fuoco' }] },
];

export function capabilityDetails(multiclass: boolean, many = false): Record<string, Detail> {
  const entries = [...capabilityGroups(multiclass, many).flatMap(group => group.entries), ...spells, ...inventory];
  const details: Record<string, Detail> = Object.fromEntries(entries.map(entry => [entry.name, entry]));
  for (const pool of capabilityPools(multiclass, many)) details[pool.name] = { ...pool, parts: details[pool.name]?.parts };
  for (const spell of spells) {
    const detail = details[spell.name];
    details[spell.name] = { ...detail, source: `${spell.source} · ${spellCatalog}` };
  }
  if (multiclass) {
    details['Bastone ferrato'] = {
      ...details['Bastone ferrato'],
      parts: [...(details['Bastone ferrato'].parts ?? []), { label: 'Maestria', value: 'Abbattere' }],
      description: 'Iria padroneggia la maestria Abbattere. Quando colpisce con il bastone può costringere il bersaglio a un tiro salvezza di Costituzione per evitare di cadere prono.',
    };
  }
  for (const entry of [...spells, ...inventory]) {
    const favorite = findAttackFavorite(entry.name, multiclass);
    if (!favorite) continue;
    const projected = favoriteAttackParts(favorite);
    const retained = (details[entry.name].parts ?? []).filter(part => !projected.some(stat => stat.label === part.label));
    details[entry.name] = { ...details[entry.name], parts: [...retained, ...projected] };
  }
  details['Conversioni di Forma Selvatica'] = details['Rinascita Selvatica'] ?? {
    source: 'Druido · livello 5',
    description: 'Rinascita Selvatica si acquisisce al 5° livello da Druido. In questa progressione Iria ha raggiunto il 3° livello da Druido.',
  };
  details['Attesa del Dungeon Master'] = {
    description: 'Il Dungeon Master sceglie i personaggi e dichiara il riposo. Da questa scheda puoi consultare l’anteprima personale dei recuperi e delle scelte disponibili.',
  };
  return details;
}

export function poolBalance(pool: Pool, balances: Record<string, number>): number {
  return Math.max(0, Math.min(pool.max, balances[pool.name] ?? pool.current));
}

export function recoveryAmount(pool: Pool, rest: Rest, balances: Record<string, number>): number {
  const missing = pool.max - poolBalance(pool, balances);
  if (!pool.rest.includes(rest)) return 0;
  return rest === 'short' && pool.kind === 'ability' ? Math.min(1, missing) : missing;
}
