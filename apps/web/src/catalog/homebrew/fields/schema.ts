import schemaDocument from '../../../../../../contracts/compendium/domains/data.schema.json' with { type: 'json' };

export type CatalogReference = { id: string; kind: string; name: string };
export type DraftData = Record<string, unknown>;
export type Scalar = string | number | boolean;
export type FieldSchema = {
  $ref?: string;
  type?: 'object' | 'array' | 'string' | 'number' | 'integer' | 'boolean';
  title?: string;
  const?: Scalar;
  default?: Scalar;
  enum?: Scalar[];
  properties?: Record<string, FieldSchema>;
  required?: string[];
  oneOf?: FieldSchema[];
  if?: FieldSchema;
  then?: FieldSchema;
  else?: FieldSchema;
  not?: FieldSchema;
  items?: FieldSchema;
  minimum?: number;
  maximum?: number;
  exclusiveMinimum?: number;
  minItems?: number;
  maxItems?: number;
  maxLength?: number;
  'x-target-kinds'?: string[];
};

const definitions = (schemaDocument as unknown as { $defs: Record<string, FieldSchema> }).$defs;

const kinds: Record<string, string> = {
  class: 'Classe', subclass: 'Sottoclasse', progression: 'Progressione', resource: 'Risorsa',
  feature: 'Privilegio', option: 'Opzione', species: 'Specie', lineage: 'Lignaggio',
  trait: 'Tratto', background: 'Background', feat: 'Talento', spell: 'Incantesimo', currency: 'Valuta',
  item: 'Oggetto', equipment: 'Equipaggiamento', weapon: 'Arma', armor: 'Armatura',
  shield: 'Scudo', 'magic-item': 'Oggetto magico', creature: 'Creatura', vehicle: 'Veicolo', npc: 'PNG',
  action: 'Azione', condition: 'Condizione', effect: 'Effetto', table: 'Tabella',
  rule: 'Regola', setting: 'Ambientazione', adventure: 'Avventura', lore: 'Lore',
  'damage-type': 'Tipo di danno', language: 'Lingua', skill: 'Abilità', proficiency: 'Competenza',
};

const fields: Record<string, string> = {
  rules: "Regole operative", semanticCategory: "Definizione di categoria", semanticTags: "Categorie semantiche",
  contributions: "Contributi", requires: "Requisiti", durationRounds: "Durata in round",
  maximumByProficiency: "Capienza pari al bonus di competenza", restRecovery: "Quantità recuperata al riposo",
  abilityOptions: 'Aumenti di caratteristica', alternateDamage: 'Danno alternativo',
  anyEligible: 'Tutti i talenti per cui si soddisfano i prerequisiti',
  armorBonus: 'Bonus alla classe armatura', attunement: 'Richiede sintonia', attunementRequirement: 'Requisito di sintonia',
  base: 'Oggetto base', body: 'Testo', bonus: 'Bonus', bonusActions: 'Azioni bonus',
  cantrips: 'Trucchetti', castingAlternatives: 'Tempi di lancio alternativi', categories: 'Categorie di talento',
  category: 'Categoria', charges: 'Cariche', cells: 'Celle', choose: 'Numero da scegliere',
  condition: 'Condizione', conditions: 'Condizioni', consumed: 'Si consuma',
  contribution: 'Contributo agli slot multiclasse', cost: 'Costo', currency: 'Valuta', fromChoice: 'Scelta di competenza', note: 'Nota', defenses: 'Difese',
  dexterityCap: 'Limite di Destrezza', dice: 'Dadi', divisor: 'Divisore del livello di classe', durationAlternatives: 'Durate alternative',
  economy: 'Tipo di azione', endsOn: 'Termina quando', entry: 'Riferimento', equals: 'Uguale alla velocità di',
  exchange: 'Tasso di cambio', featChoices: 'Scelte di talenti', feats: 'Talenti', feet: 'Piedi', fixed: 'Valore fisso', footprint: 'Ingombro',
  heading: 'Titolo', height: 'Altezza', heightFeet: 'Altezza in piedi', hitDice: 'Dadi vita',
  immunities: 'Immunità', increase: 'Aumento', lairActions: 'Azioni di tana', legendaryActions: 'Azioni leggendarie',
  lengthFeet: 'Lunghezza in piedi', list: 'Lista degli incantesimi', longRangeFeet: 'Gittata lunga in piedi', mastery: 'Maestria',
  mode: 'Modalità', modifier: 'Modificatore', multiclassChoices: 'Scelte multiclasse',
  multiclassGrants: 'Concessioni multiclasse', multiclassPrerequisites: 'Prerequisiti multiclasse',
  mythicActions: 'Azioni mitiche', orientation: 'Orientamento', pact: 'Slot della Magia del Patto',
  prepared: 'Incantesimi preparati', progression: 'Progressione',
  properties: 'Proprietà', quantity: 'Quantità', radiusFeet: 'Raggio in piedi', rangeFeet: 'Gittata in piedi',
  reactions: 'Reazioni', recharge: 'Ricarica', regionalEffects: 'Effetti regionali', repeatable: 'Ripetibile',
  replacements: 'Sostituzioni', rounding: 'Arrotondamento',
  resistances: 'Resistenze', resource: 'Risorsa', save: 'Tiro salvezza', saves: 'Tiri salvezza',
  script: 'Scrittura', sections: 'Sezioni', sideFeet: 'Lato in piedi', sides: 'Facce',
  slots: 'Slot incantesimo', spellbook: 'Libro degli incantesimi', spellcasting: 'Incantesimi',
  spellRecognition: 'Identificazione di un incantesimo', baseDc: 'CD base', skill: 'Abilità', advantage: 'Vantaggio',
  stacking: 'Cumulabilità', stat: 'Valore da modificare', stealthDisadvantage: 'Svantaggio a Furtività',
  strengthRequired: 'Forza richiesta', success: 'Con un successo', symbol: 'Simbolo', tags: 'Etichette',
  tokenAsset: 'Risorsa grafica del token', trigger: 'Innesco', variant: 'Variante', visual: 'Presenza sulla mappa',
  vulnerabilities: 'Vulnerabilità', weightLb: 'Peso in libbre', widthFeet: 'Larghezza in piedi',
  str: 'Forza', dex: 'Destrezza', con: 'Costituzione', int: 'Intelligenza', wis: 'Saggezza', cha: 'Carisma',
  abilityIncreaseCap: 'Tetto dei punteggi per questo aumento',
  ability: 'Caratteristica', abilities: 'Caratteristiche', actions: 'Azioni',
  amount: 'Valore', area: 'Area', armorClass: 'Classe armatura', attackBonus: 'Bonus di attacco',
  castingTime: 'Tempo di lancio', challenge: 'Grado di sfida', choices: 'Gruppi di scelta',
  class: 'Classe', columns: 'Colonne', components: 'Componenti', concentration: 'Concentrazione',
  count: 'Numero di scelte', damage: 'Danno', dc: 'Classe difficoltà', description: 'Descrizione',
  direction: 'Direzione', distance: 'Distanza', duration: 'Durata', effects: 'Effetti',
  entries: 'Voci', equipment: 'Equipaggiamento', features: 'Privilegi', formula: 'Formula dei dadi',
  grants: 'Concessioni', hitDie: 'Dado vita', hitPoints: 'Punti ferita', id: 'Identificativo',
  kind: 'Tipo', label: 'Etichetta', languages: 'Lingue', length: 'Lunghezza', level: 'Livello',
  levels: 'Progressione per livello', magnitude: 'Intensità', material: 'Materiale',
  max: 'Massimo', maximum: 'Massimo', min: 'Minimo', minimum: 'Minimo', modifiers: 'Modificatori',
  movement: 'Movimento', name: 'Nome', notes: 'Note', operation: 'Operazione', options: 'Opzioni',
  origin: 'Origine sulla mappa', parent: 'Classe base', persistence: 'Persistenza',
  prerequisites: 'Prerequisiti', proficiency: 'Competenza', radius: 'Raggio', range: 'Gittata',
  rarity: 'Rarità', recovery: 'Recupero', references: 'Riferimenti', resources: 'Risorse', ritual: 'Rituale',
  roll: 'Tiro', rows: 'Righe', savingThrows: 'Tiri salvezza', school: 'Scuola',
  senses: 'Sensi', shape: 'Forma', size: 'Taglia', skills: 'Abilità', somatic: 'Somatica',
  source: 'Origine', speed: 'Velocità', statBlock: 'Scheda della creatura', subclasses: 'Sottoclassi',
  target: 'Voce di catalogo', targets: 'Bersagli', text: 'Testo', traits: 'Tratti',
  type: 'Tipo', unit: 'Unità di misura', value: 'Valore', verbal: 'Verbale',
  vtt: 'Posizionamento sul VTT', weight: 'Peso', width: 'Larghezza',
};

const options: Record<string, string> = {
  historical: 'Regole precedenti', gamingSet: 'Set da gioco della competenza',
  equipmentFromProficiency: 'Equipaggiamento della competenza', 'gaming-set': 'Set da gioco',
  up: 'Per eccesso', down: 'Per difetto', feat: 'Talento', spell: 'Incantesimo',
  action: 'Azione', 'bonus-action': 'Azione bonus', reaction: 'Reazione',
  'until-ended': 'Fino al termine', 'concentration-lost': 'Perdita di concentrazione',
  elapsed: 'Scadenza', dismissed: 'Congedo', dispelled: 'Dissoluzione',
  triggered: 'Attivazione', rest: 'Riposo', destroyed: 'Distruzione', manual: 'Fine manuale',
  'short-rest': 'Riposo breve', 'long-rest': 'Riposo lungo', dawn: 'Alba', daily: 'Ogni giorno',
  turn: 'Turno', week: 'Settimana', year: 'Anno', instant: 'Istantanea',
  persistent: 'Persistente', none: 'Nessuno', direction: 'Direzione', special: 'Speciale',
  hemisphere: 'Emisfero', emanation: 'Emanazione', square: 'Quadrato', wall: 'Parete',
  minimum: 'Minimo', maximum: 'Massimo', advantage: 'Vantaggio', disadvantage: 'Svantaggio',
  sameCastingClass: 'Classe di lancio posseduta', arcana: 'Arcana',
  level: 'Livello minimo', ability: 'Punteggio di caratteristica', rule: 'Regola descrittiva',
  proficiency: 'Competenza', modifier: 'Modificatore', resource: 'Risorsa',
  walk: 'Camminare', fly: 'Volare', climb: 'Scalare', swim: 'Nuotare', burrow: 'Scavare', hover: 'Fluttuare',
  negates: 'Annulla', half: 'Dimezza', custom: 'Personalizzato', 'very-rare': 'Molto raro',
  artifact: 'Artefatto', varies: 'Variabile', unknown: 'Sconosciuta', free: 'Libera', other: 'Altro',
  replace: 'Sostituisci', stack: 'Cumula', highest: 'Mantieni il più alto',
  self: 'Personale', touch: 'A contatto', distance: 'A distanza', sight: 'A vista',
  unlimited: 'Illimitata', instantaneous: 'Istantanea', timed: 'A tempo', permanent: 'Permanente',
  cone: 'Cono', cube: 'Cubo', cylinder: 'Cilindro', line: 'Linea', sphere: 'Sfera',
  point: 'Punto', caster: 'Incantatore', target: 'Bersaglio', creature: 'Creatura',
  round: 'Round', minute: 'Minuto', hour: 'Ora', day: 'Giorno', feet: 'Piedi', foot: 'Piedi',
  tiny: 'Minuscola', small: 'Piccola', medium: 'Media', large: 'Grande',
  huge: 'Enorme', gargantuan: 'Mastodontica',
  common: 'Comune', uncommon: 'Non comune', rare: 'Raro', veryRare: 'Molto raro', legendary: 'Leggendario',
  str: 'Forza', dex: 'Destrezza', con: 'Costituzione', int: 'Intelligenza',
  wis: 'Saggezza', cha: 'Carisma', strength: 'Forza', dexterity: 'Destrezza',
  constitution: 'Costituzione', intelligence: 'Intelligenza', wisdom: 'Saggezza', charisma: 'Carisma',
  all: 'Tutti i requisiti', any: 'Almeno un requisito', not: 'Escludi', add: 'Somma',
  multiply: 'Moltiplica', set: 'Imposta', entry: 'Voce di catalogo',
};

function humanize(value: string) {
  const phrase = value.replace(/([a-z0-9])([A-Z])/g, '$1 $2').replace(/[-_]/g, ' ');
  return phrase.charAt(0).toUpperCase() + phrase.slice(1);
}

export const editableKinds = schemaDocument['x-entry-kinds'];
export const kindLabel = (kind: string) => kinds[kind] ?? humanize(kind);
const contextualLabels: Record<string, Record<string, string>> = {
  featChoices: { entries: 'Talenti specifici' },
  list: { class: 'Lista di classe', entries: 'Incantesimi specifici' },
  pact: { count: 'Numero di slot del patto', level: 'Livello degli slot del patto' },
  replacements: { kind: 'Tipo di sostituzione' },
  slots: { level: 'Livello dello slot' },
};
export const fieldLabel = (name: string, parent?: string) =>
  (parent ? contextualLabels[parent]?.[name] : undefined) ?? fields[name] ?? humanize(name);
export const optionLabel = (option: Scalar) => options[String(option)] ?? humanize(String(option));

export function dataSchema(kind: string) {
  return editableKinds.includes(kind) ? definitions[kind] : undefined;
}

export function resolveSchema(schema: FieldSchema): FieldSchema {
  const prefix = '#/$defs/';
  if (!schema.$ref?.startsWith(prefix)) return schema;
  const definition = definitions[schema.$ref.slice(prefix.length)];
  if (!definition) return schema;
  const { $ref, ...overrides } = schema;
  return { ...resolveSchema(definition), ...overrides };
}

export function record(value: unknown): DraftData {
  return value !== null && typeof value === 'object' && !Array.isArray(value) ? value as DraftData : {};
}

// Conditions may refine suggestion metadata without replacing the base field constraints.
function constrainTargets(field: FieldSchema, constraint: FieldSchema): FieldSchema {
  const resolved = resolveSchema(field);
  const targets = constraint['x-target-kinds'];
  const children = constraint.properties;
  const properties = resolved.properties;
  const items = resolved.items && constraint.items ? constrainTargets(resolved.items, constraint.items) : resolved.items;
  return {
    ...resolved,
    ...(targets ? { 'x-target-kinds': targets } : {}),
    ...(items ? { items } : {}),
    ...(properties && children ? {
      properties: Object.fromEntries(Object.entries(properties).map(([name, property]) =>
        [name, children[name] ? constrainTargets(property, children[name]) : property])),
    } : {}),
  };
}

export function objectFields(schema: FieldSchema, object: DraftData) {
  const when = Object.entries(schema.if?.properties ?? {});
  const conditional = when.length > 0 && when.every(([name, field]) => field.const !== undefined && Object.hasOwn(object, name));
  const constrained = conditional
    ? (when.every(([name, field]) => object[name] === field.const) ? schema.then : schema.else)?.properties
    : undefined;
  const incompatible = schema.not?.required ?? [];
  return Object.entries(schema.properties ?? {})
    .filter(([name, field]) => {
      const required = schema.required?.includes(name);
      if (required) return resolveSchema(field).const === undefined;
      return Object.hasOwn(object, name) || !incompatible.includes(name)
        || !incompatible.every((key) => key === name || Object.hasOwn(object, key));
    })
    .map(([name, field]): [string, FieldSchema] => [name, constrained?.[name] ? constrainTargets(field, constrained[name]) : field]);
}

export function variants(schema: FieldSchema) {
  const branches = schema.oneOf?.map(resolveSchema) ?? [];
  if (!schema.properties || branches.some((branch) => branch.type || branch.properties)) return branches;

  // A required-only oneOf distinguishes mutually exclusive properties of the same object.
  const excluded = new Set(branches.flatMap((branch) => branch.required ?? []));
  return branches.map((branch) => {
    const required = new Set([...schema.required ?? [], ...branch.required ?? []]);
    const properties = Object.fromEntries(Object.entries(schema.properties ?? {})
      .filter(([name]) => !excluded.has(name) || required.has(name)));
    return {
      ...schema, oneOf: undefined, properties, required: [...required],
      title: branch.title ?? branch.required?.map((name) => fieldLabel(name)).join(' / '),
    };
  });
}

export function discriminant(schema: FieldSchema) {
  const constants = Object.entries(schema.properties ?? {}).filter(([, property]) => resolveSchema(property).const !== undefined);
  return constants.find(([name]) => name === 'kind' || name === 'shape') ?? constants[0];
}

export function variantIndex(value: unknown, branches: FieldSchema[]) {
  const taggedIndex = branches.findIndex((branch) => {
    const tag = discriminant(branch);
    return tag && record(value)[tag[0]] === resolveSchema(tag[1]).const;
  });
  if (taggedIndex !== -1) return taggedIndex;
  const object = record(value);
  const objectIndex = branches.findIndex((branch) => branch.type === 'object' && !discriminant(branch)
    && branch.required?.length && branch.required.every((name) => Object.hasOwn(object, name)));
  if (objectIndex !== -1) return objectIndex;
  return branches.findIndex((branch) => {
    if (branch.const !== undefined) return value === branch.const;
    if (branch.enum) return branch.enum.some((option) => option === value);
    return !discriminant(branch) && !(branch.type === 'object' && branch.required?.length) && (
      branch.type === typeof value && (branch.type !== 'object' || value !== null && !Array.isArray(value))
      || branch.type === 'array' && Array.isArray(value)
      || branch.type === 'integer' && typeof value === 'number' && Number.isInteger(value)
    );
  });
}

export function initialValue(unresolved: FieldSchema): unknown {
  const schema = resolveSchema(unresolved);
  const primary = variants(schema)[0];
  if (primary) return initialValue(primary);
  if (schema.default !== undefined) return schema.default;
  if (schema.const !== undefined) return schema.const;
  if (schema.enum?.length) return schema.enum[0];
  switch (schema.type) {
    case 'object': {
      const fields = Object.entries(schema.properties ?? {});
      return Object.fromEntries(fields
        .filter(([name]) => schema.required?.includes(name))
        .map(([name, field]) => [name, initialValue(field)]));
    }
    case 'array': {
      const item = schema.items;
      return item ? Array.from({ length: schema.minItems ?? 0 }, () => initialValue(item)) : [];
    }
    case 'boolean': return false;
    case 'integer':
    case 'number': return schema.minimum ?? (schema.exclusiveMinimum !== undefined ? schema.exclusiveMinimum + 1 : Math.min(0, schema.maximum ?? 0));
    default: return '';
  }
}

export function defaultData(kind: string): DraftData {
  const schema = dataSchema(kind);
  return schema ? record(initialValue(schema)) : {};
}

export function updateProperty(value: DraftData, key: string, field: unknown) {
  if (field !== undefined) return { ...value, [key]: field };
  const updated = { ...value };
  delete updated[key];
  return updated;
}

export function moveRow(rows: unknown[], index: number, step: -1 | 1) {
  const destination = index + step;
  if (index < 0 || index >= rows.length || destination < 0 || destination >= rows.length) return rows;
  const updated = [...rows];
  [updated[index], updated[destination]] = [updated[destination], updated[index]];
  return updated;
}

function records(value: unknown): DraftData[] {
  return Array.isArray(value) ? value.map(record) : [];
}

export function progressPreview(data: DraftData) {
  return records(data.levels).flatMap((row) => {
    if (typeof row.level !== 'number') return [];

    const grants = records(row.grants);
    const entries = [
      ...records(row.features), ...records(row.subclasses), ...records(row.resources),
      ...grants.map((grant) => record(grant.entry)),
    ];
    const references = entries.flatMap(({ target }) => typeof target === 'string' && target ? [target] : []);
    const descriptions = grants.flatMap((grant) => {
      if (typeof grant.description === 'string' && grant.description) return [grant.description];
      const modifier = record(grant.modifier);
      if (typeof modifier.stat === 'string' && modifier.stat && typeof modifier.operation === 'string') {
        return [`${modifier.stat} · ${optionLabel(modifier.operation)} ${modifier.value ?? ''}`.trim()];
      }
      return [];
    });
    for (const { id, min, max } of records(row.choices)) {
      if (typeof id !== 'string' || !id || typeof min !== 'number' || typeof max !== 'number') continue;
      descriptions.push(`Scelta ${id} (${min === max ? min : `${min}–${max}`})`);
    }
    if (typeof row.maximum === 'number') descriptions.push(`Massimo: ${row.maximum}`);

    return [{ level: row.level, references, descriptions }];
  }).sort((left, right) => left.level - right.level);
}

export function tableWithColumns(data: DraftData, columns: string[], previousIndices: number[]): DraftData {
  const rows = Array.isArray(data.rows) ? data.rows : [];
  return {
    ...data, columns,
    rows: rows.map((row: unknown) => {
      const current = record(row);
      const cells = Array.isArray(current.cells) ? current.cells : [];
      return { ...current, cells: previousIndices.map((index) => cells[index] ?? '') };
    }),
  };
}
