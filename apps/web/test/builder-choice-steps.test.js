import assert from 'node:assert/strict';
import { after, before, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { createServer } from 'vite';

let vite;
let steps;
let render;
let EntryFacts;
let RulesSummary;
before(async () => {
  vite = await createServer({
    root: fileURLToPath(new URL('../', import.meta.url)),
    configFile: false,
    plugins: [svelte()],
    server: {middlewareMode: true, ws: false, watch: null},
  });
  const load = name => vite.ssrLoadModule(`/src/builder/steps/${name}Step.svelte`).then(module => module.default);
  steps = await Promise.all(['Options', 'Equipment', 'Proficiencies', 'Features', 'Hp'].map(load));
  ({render} = await vite.ssrLoadModule('svelte/server'));
  ({default: EntryFacts} = await vite.ssrLoadModule('/src/catalog/EntryFacts.svelte'));
  ({default: RulesSummary} = await vite.ssrLoadModule('/src/builder/RulesSummary.svelte'));
});
after(() => vite?.close());

const reference = entryId => ({packId: 'atlas', packVersion: '1.0.0', entryId, revision: 1});
const classRef = reference('class.atlas.traveller');
const background = reference('background.atlas.conservator');
const trait = reference('trait.atlas.fey-step');
const rope = reference('equipment.atlas.rope');
const currency = reference('currency.atlas.gold');
const navigation = reference('skill.atlas.navigation');
const history = reference('skill.atlas.history');
const cartography = reference('proficiency.atlas.cartography');
const options = [[classRef, 'Viandante'], [background, 'Conservatore'], [trait, 'Fey Step'],
  [navigation, 'Navigazione'], [history, 'Storia'], [cartography, 'Cartografia']]
  .map(([reference, name]) => ({reference, name, kind: reference.entryId.split('.')[0],
    proficiencyCategory: reference === cartography ? 'tool' : undefined}));
const option = (id, name, benefits = [], pendingChoices = []) => ({id, name, available: true, issues: [], benefits, pendingChoices});
const benefits = (entry, name, quantity) => [{kind: 'entry', entry, name, quantity}];
const group = (id, source, step, label, options, extra = {}) => ({id, source, step, label, options, level: 1, min: 1, max: 1, ...extra});

function markup(step, choices, selections, extra = {}, build = {}) {
  return render(steps[step], {props: {
    campaignId: 'fixture', options, input: {classes: [classRef], background, choices: selections, ...build},
    evaluation: {choices, retainedChoices: selections, issues: [], classLevels: [], levels: [], grants: [], ...extra}, disabled: false, onChange() {},
  }}).body.replace(/<!--.*?-->/g, '');
}

test('only Equipment shows every legacy kit branch and its active nested choice', () => {
  const classKits = group('class-kit', classRef, 'options', 'Kit di classe', [
    option('a', 'Ramo A', benefits(rope, 'Corda', 2), [{label: 'Scegli una mappa', min: 1, max: 1}]),
    option('b', 'Ramo B', [{...benefits(currency, 'Monete d’oro', 35)[0], coin: 'gp'}]),
    {...option('c', 'Ramo C', [{...benefits(currency, 'Monete d’oro', 40)[0], coin: 'gp'}]), label: 'Ramo C'},
  ], {equipment: true});
  const backgroundKits = group('background-kit', background, 'options', 'Kit di background', [
    option('a', 'Mappa stellare'), option('b', 'Fondi personali', benefits(currency, 'Monete d’oro', 20)),
  ], {equipment: true});
  const child = group('class-map', classRef, 'options', 'Scegli una mappa', [option('island', 'Mappa dell’isola')],
    {equipment: true, parentChoiceId: classKits.id, parentOptionId: 'a'});
  const selections = {'class-kit': ['a'], 'background-kit': ['b']};
  assert.doesNotMatch(markup(0, [classKits, backgroundKits, child], selections), /Kit di classe|Mappa dell’isola|Ramo C/);
  for (const step of [1]) {
    const html = markup(step, [classKits, backgroundKits, child], selections);
    assert.match(html, /Ramo C/);
    assert.match(html, /2 × Corda/);
    assert.match(html, /40 mo/);
    assert.match(html, /Solo monete/);
    assert.match(html, /Mappa dell’isola/);
    assert.match(html, /Kit di background/);
    assert.equal(html.match(/Scegli una mappa/g)?.length, 1);
    const changed = markup(step, [classKits, backgroundKits, child], {...selections, 'class-kit': ['c']});
    assert.match(changed, /Scegli una mappa[\s\S]*1 da scegliere/);
    assert.doesNotMatch(changed, /Mappa dell’isola/);
  }
});

test('season descriptions and weapon mastery have independent detail controls in Options', () => {
  const season = group('fey-step-season', trait, 'options', 'Stagione iniziale', [
    option('spring', 'Primavera', [{kind: 'rule', description: 'Teletrasporta un alleato.'}]),
    option('summer', 'Estate', [{kind: 'rule', description: 'Infligge danni da fuoco.'}]),
    option('autumn', 'Autunno', [{kind: 'rule', description: 'Affascina una creatura.'}]),
    {...option('winter', 'Inverno', [{kind: 'rule', description: 'Spaventa una creatura.'},
      ...benefits(reference('option.atlas.winter'), 'Inverno', 1)]), entry: reference('option.atlas.winter')},
  ]);
  const specialty = group('specialty', background, 'options', 'Specialità', [option('restorer', 'Restauro')], {min: 0});
  const crossing = group('crossing', trait, 'options', 'Destinazione', [option('island', 'Isola')]);
  const mastery = group('mastery', classRef, 'options', 'Maestria delle armi', [
    {...option('maul', 'Maglio', [{kind: 'weaponMastery', entry: reference('weapon.atlas.maul'),
      mastery: reference('feature.atlas.topple'), name: 'Abbattere'}]), entry: reference('weapon.atlas.maul')},
    {...option('bow', 'Arco non idoneo', [{kind: 'weaponMastery', entry: reference('weapon.atlas.bow'),
      mastery: reference('feature.atlas.slow'), name: 'Rallentare'}]), available: false},
  ]);
  const html = markup(0, [season, specialty, crossing, mastery], {[season.id]: ['winter']});
  assert.equal(html.match(/<h3\b[^>]*>Fey Step<\/h3>/g)?.length, 1);
  assert.match(html, /Destinazione/);
  assert.match(html, /Maestria delle armi[\s\S]*Abbattere/);
  for (const text of ['Dettagli di Fey Step', 'Dettagli di Primavera', 'Dettagli di Estate', 'Dettagli di Autunno',
    'Dettagli di Inverno', 'Dettagli di Maglio', 'Restauro', 'Scelta facoltativa']) {
    assert.ok(html.includes(text), text);
  }
  assert.doesNotMatch(html, /Spaventa una creatura\.|Arco non idoneo/);
  assert.doesNotMatch(markup(1, [season, specialty], {}), /Restauro|Stagione iniziale/);
});

test('proficiencies enter each domain once with combined origins and separate expertise', () => {
  const proficiency = {...option('navigation', 'Navigazione'), entry: navigation};
  const unavailable = {...option('owned', 'Storia'), available: false, issues: [{code: 'duplicate_proficiency', message: 'technical duplicate'}]};
  const choice = group('class-skill', classRef, 'proficiencies', 'Abilità di classe', [proficiency, unavailable], {min: 2, max: 2});
  const common = reference('language.atlas.common');
  const elven = reference('language.atlas.elven');
  const dwarven = reference('language.atlas.dwarven');
  const languages = group('standard-languages', background, 'proficiencies', 'Scegli lingue standard', [
    {...option('elven', 'Elfico'), entry: elven}, {...option('dwarven', 'Nanico'), entry: dwarven},
  ], {min: 2, max: 2});
  const explorer = group('explorer-languages', reference('feature.atlas.expert-explorer'), 'proficiencies', 'Lingue da esploratore', [
    {...option('elven', 'Elfico bloccato'), entry: elven, available: false, issues: unavailable.issues},
    {...option('dwarven', 'Nanico'), entry: dwarven},
  ]);
  const html = markup(2, [choice, languages, explorer], {'class-skill': ['navigation', 'owned', 'missing'], 'standard-languages': ['elven']},
    {retainedChoices: {'class-skill': ['navigation'], 'standard-languages': ['elven']}, stats: {proficiencies: [
    {entry: navigation, key: navigation.entryId, sources: [classRef], expertiseSources: [background]},
    {entry: history, key: history.entryId, sources: [classRef, background]},
    {entry: cartography, key: cartography.entryId, sources: [background]},
    {entry: common, key: common.entryId, sources: [background]},
  ]}});
  assert.match(html, /<h3\b[^>]*>Abilità<\/h3>/);
  assert.match(html, /<h3\b[^>]*>Strumenti<\/h3>/);
  assert.match(html, /<h3\b[^>]*>Lingue<\/h3>[\s\S]*Scegli lingue standard[\s\S]*1 di 2 scelte confermate/);
  assert.match(html, /Storia[\s\S]*Viandante[\s\S]*Conservatore/);
  assert.match(html, /Maestria[\s\S]*Conservatore/);
  assert.match(html, /Lingue da esploratore[\s\S]*type="checkbox"[^>]*>[\s\S]*Nanico/);
  const stale = html.match(/<input (?=[^>]*aria-invalid="true")[^>]*>/)?.[0] ?? '';
  assert.match(stale, /type="checkbox"[^>]*checked/);
  assert.doesNotMatch(stale, /disabled/);
  assert.match(html, /Rimuovi scelte non disponibili/);
  assert.match(html, /1 di 2 scelte confermate/);
  assert.doesNotMatch(html, />Concesse<|>Selezionate<|Elfico bloccato|già acquisita|technical duplicate/);
});

test('a full proficiency group keeps eligible alternatives visible and disables only new selections', () => {
  const languages = group('explorer-languages', reference('feature.atlas.expert-explorer'), 'proficiencies',
    'Lingue da esploratore', [
      {...option('abyssal', 'Abissale'), entry: reference('language.atlas.abyssal')},
      {...option('celestial', 'Celestiale'), entry: reference('language.atlas.celestial')},
      {...option('draconic', 'Draconico'), entry: reference('language.atlas.draconic')},
      {...option('elven', 'Elfico'), entry: reference('language.atlas.elven'), available: false},
    ], {min: 2, max: 2});

  const full = markup(2, [languages], {[languages.id]: ['abyssal', 'celestial']});
  assert.match(full, /2 di 2 scelte confermate\. Deseleziona un’opzione per sceglierne un’altra\./);
  assert.match(full, /<input (?=[^>]*type="checkbox")(?=[^>]*disabled)[^>]*>\s*<span[^>]*>Draconico<\/span>/);
  assert.match(full, /<input (?=[^>]*type="checkbox")(?=[^>]*checked)(?![^>]*disabled)[^>]*>\s*<span[^>]*>Abissale<\/span>/);
  assert.doesNotMatch(full, /Elfico/);

  const reopened = markup(2, [languages], {[languages.id]: ['celestial']});
  assert.doesNotMatch(reopened, /Deseleziona un’opzione/);
  assert.match(reopened, /<input (?=[^>]*type="checkbox")(?![^>]*disabled)[^>]*>\s*<span[^>]*>Draconico<\/span>/);
  assert.doesNotMatch(reopened, /Elfico/);
});

test('full class skill groups preserve alternatives from legacy and current proficiency grants', () => {
  const skills = group('skills', classRef, 'proficiencies', 'Abilità di classe', [
    option('navigation', 'Navigazione', [{kind: 'proficiency', entry: navigation}]),
    option('history', 'Storia', [{kind: 'proficiency', entry: history}]),
    option('insight', 'Intuizione', [{kind: 'proficiency', entry: reference('skill.atlas.insight')}]),
    option('legacy-skill', 'Nodi', [{kind: 'proficiency', entry: reference('proficiency.atlas.knots'), proficiencyCategory: 'skill'}]),
  ], {min: 2, max: 2});

  const html = markup(2, [skills], {skills: ['navigation', 'history']});
  assert.match(html, /disabled[^>]*>\s*<span[^>]*>Intuizione<\/span>/);
  assert.match(html, /disabled[^>]*>\s*<span[^>]*>Nodi<\/span>/);
});

test('full expertise and tool groups retain their compact selection lists', () => {
  const expertise = group('expertise', classRef, 'proficiencies', 'Maestria nelle abilità', [
    option('navigation', 'Navigazione', [{kind: 'expertise', entry: navigation}]),
    option('history', 'Storia', [{kind: 'expertise', entry: history}]),
    option('insight', 'Intuizione', [{kind: 'expertise', entry: reference('skill.atlas.insight')}]),
  ], {min: 2, max: 2});
  const tools = group('tools', background, 'proficiencies', 'Strumenti', [
    option('smithing', 'Forgiatura', [{kind: 'proficiency', entry: reference('proficiency.atlas.smithing'), proficiencyCategory: 'tool'}]),
    option('cartography', 'Cartografia', [{kind: 'proficiency', entry: cartography, proficiencyCategory: 'tool'}]),
    option('brewing', 'Birrificazione', [{kind: 'proficiency', entry: reference('proficiency.atlas.brewing'), proficiencyCategory: 'tool'}]),
  ], {min: 2, max: 2});
  const html = markup(2, [expertise, tools], {expertise: ['navigation', 'history'], tools: ['smithing', 'cartography']});
  assert.match(html, /Navigazione/);
  assert.match(html, /Forgiatura/);
  assert.doesNotMatch(html, /Intuizione|Birrificazione|Deseleziona un’opzione/);
});


test('Equipment shows the original mixed purse and an equivalent spendable balance', () => {
  const html = markup(1, [], {}, {
    shop: {sources: [{source: background, items: [], coins: {pp: 2, ep: 3}, copper: 2150,
      notes: ['Il Dungeon Master concorda il ricordo del personaggio.']}],
    coins: {pp: 2, ep: 3}, budgetCopper: 2150, spentCopper: 0, remainingCopper: 2150, purchases: []},
  });
  assert.match(html, /Saldo[\s\S]*21 mo, 5 ma/);
  assert.match(html, /Monete nel borsellino[\s\S]*2 mp, 3 me/);
  assert.match(html, /Il Dungeon Master concorda il ricordo del personaggio/);
});

test('equipment keeps armor from later progression available outside the starting budget', () => {
  const armor = reference('armor.atlas.guardian');
  const html = markup(1, [], {}, {
    grants: [{source: classRef, level: 3, benefit: {kind: 'entry', entry: armor, quantity: 1}}],
    shop: {sources: [], purchases: [], coins: {}, budgetCopper: 0, spentCopper: 0, remainingCopper: 0},
  }, {equipped: [armor]});
  assert.match(html, /aria-label="Equipaggia Voce del Compendium"/);
  assert.doesNotMatch(html, /da rimuovere/);
});


test('features keep the actual level and open details independently of style selection', () => {
  const otherClass = reference('class.atlas.scout');
  const defense = reference('feat.atlas.defense');
  const dueling = reference('feat.atlas.dueling');
  const styles = group('class/levels/1/fighting-style-1', classRef, 'features', 'Stile di combattimento', [
    {...option('defense', 'Difesa'), entry: defense},
    {...option('dueling', 'Duello'), entry: dueling},
  ]);
  const html = markup(3, [styles], {[styles.id]: ['defense']}, {
    levels: [{level: 1, class: classRef, classLevel: 1}, {level: 2, class: otherClass, classLevel: 1}],
    classLevels: [{class: classRef, level: 1}, {class: otherClass, level: 1}],
    grants: [{level: 1, source: classRef, benefit: {kind: 'entry', entry: defense}}],
  }, {classes: [classRef, otherClass]});
  assert.match(html, /Livello 1[\s\S]*Viandante[\s\S]*livello di classe 1/);
  assert.doesNotMatch(html, /Nessun privilegio aggiuntivo a questo livello|Livello 2/);
  assert.match(html, /aria-label="Dettagli di Difesa"/);
  assert.match(html, /aria-label="Dettagli di Duello"/);
  assert.equal(html.match(/aria-haspopup="dialog"/g)?.length, 2);
  assert.match(html, /<summary\b[^>]*>Progressione futura<\/summary>/);
  assert.equal(html.match(/type="radio"/g)?.length, 2);
});

test('hit points expose the compact physical roll field and the master override', () => {
  const otherClass = reference('class.atlas.scout');
  const levels = [{level: 1, class: classRef, classLevel: 1, hitDie: 8},
    {level: 2, class: otherClass, classLevel: 1, hitDie: 10}];
  const contribution = (amount, level, source, operation = 'add') => ({amount, level, source, operation, applied: true});
  const base = {
    'ability.con.modifier': {value: -2},
    'hp.maximum': {value: 20, overrideValue: 20, contributions: [
      contribution(8, 1, classRef, 'set'), contribution(-2, 1, null),
      contribution(1, 2, otherClass, 'set'), contribution(-2, 2, null), contribution(2, 2, null),
      contribution(3, 2, background),
    ]},
  };
  const evaluated = {levels, stats: {values: base}};
  const html = markup(4, [], {}, evaluated, {classes: [classRef, otherClass], hpRolls: {2: 1}});
  assert.doesNotMatch(html, /<select/);
  assert.match(html, /PF calcolati[\s\S]*10/);
  assert.match(html, /Valore impostato dal Dungeon Master[\s\S]*20/);
  assert.match(html, /d8[\s\S]*d10/);
  assert.match(html, /Risultato del dado vita al livello 2[\s\S]*inputmode="numeric"[\s\S]*Valore fisso/);
  assert.match(html, /Minimo di livello[\s\S]*\+2/);
  assert.match(html, /Conservatore[\s\S]*\+3/);
  const invalid = markup(4, [], {}, evaluated, {classes: [classRef, otherClass], hpRolls: {2: 11}});
  assert.match(invalid, /Inserisci un risultato da 1 a 10/);
  assert.doesNotMatch(invalid, /PF calcolati[\s\S]*10/);
  const singleLevel = markup(4, [], {}, {
    levels: levels.slice(0, 1),
    stats: {values: {
      'ability.con.modifier': {value: 2},
      'hp.maximum': {value: 10, contributions: [contribution(8, 1, classRef, 'set'), contribution(2, 1, null)]},
    }},
  });
  assert.match(singleLevel, /PF massimi[\s\S]*10[\s\S]*Costituzione \+2/);
  assert.doesNotMatch(singleLevel, /Tiro fisico|Minimo di livello/);
});


test('the Features summary shows the selected subclass without another selection control', () => {
  const subclass = reference('subclass.atlas.horizon');
  const choice = group('subclass', classRef, 'class', 'Sottoclasse', [
    {...option('horizon', 'Sentiero dell’orizzonte'), entry: subclass},
  ]);
  const html = markup(3, [choice], {subclass: ['horizon']}, {
    levels: [{level: 1, class: classRef, classLevel: 1}],
    classLevels: [{class: classRef, level: 1}],
  });
  assert.match(html, /Sottoclasse[\s\S]*Sentiero dell’orizzonte/);
  assert.doesNotMatch(html, /type="radio"/);
});

test('historic catalog grants display known language selector labels without interpreting homebrew prose', () => {
  const html = render(EntryFacts, {props: {language: 'it', data: {grants: [
    {kind: 'rule', description: 'languageProficiencies: 2 × anyStandard'},
    {kind: 'rule', description: 'Vedi anyStandard nel tuo glossario.'},
  ]}}}).body;
  assert.match(html, /Scegli 2 lingue standard/);
  assert.doesNotMatch(html, /languageProficiencies:/);
  assert.match(html, /Vedi anyStandard nel tuo glossario/);
});


test('the rules summary preserves both expertise and the mastery property of a weapon', () => {
  const maul = reference('weapon.atlas.maul');
  const topple = reference('rule.atlas.topple');
  const html = render(RulesSummary, {props: {
    catalog: [...options, {reference: maul, name: 'Maglio'}, {reference: topple, name: 'Abbattere'}],
    evaluation: {issues: [], classLevels: [], grants: [], stats: {values: {}, resources: [],
      proficiencies: [{entry: navigation, key: navigation.entryId, sources: [classRef], expertiseSources: [background]}],
      weaponMasteries: [{entry: maul, mastery: topple, sources: [classRef]}],
    }},
  }}).body;
  assert.match(html, /Navigazione[\s\S]*Viandante[\s\S]*Maestria[\s\S]*Conservatore/);
  assert.match(html, /Maestria delle armi[\s\S]*Maglio[\s\S]*Abbattere[\s\S]*Viandante/);
});

test('weapon damage, range, and properties use display values from authorized links', async () => {
  const {weaponFacts} = await vite.ssrLoadModule('/src/builder/steps/weapon-choice.ts');
  const slashing = 'damage-type.atlas.slashing';
  const versatile = 'rule.atlas.versatile';
  const protectedProperty = 'rule.atlas.protected';
  const facts = weaponFacts({
    data: {
      category: 'martial',
      damage: [{dice: {count: 1, sides: 8}, type: {target: slashing}}],
      alternateDamage: [{dice: {count: 1, sides: 10, bonus: -1}, type: {target: slashing}}],
      rangeFeet: 20,
      longRangeFeet: 60,
      properties: [{target: versatile}, {target: protectedProperty}],
    },
    links: [{target: slashing, name: 'Tagliente'}, {target: versatile, name: 'Versatile'}],
  });
  assert.deepEqual(facts, [
    ['Categoria', 'Arma da guerra'],
    ['Danni', '1d8 Tagliente'],
    ['Danni alternativi', '1d10 − 1 Tagliente'],
    ['Gittata', '20/60 piedi'],
    ['Proprietà', 'Versatile'],
  ]);
});

test('a legacy kit and its unflagged child are excluded by their saved choice path', () => {
  const parent = group('class/levels/1/starting-equipment-1', classRef, 'options', 'Kit precedente', [option('a', 'Ramo legacy')]);
  const child = group(parent.id + '/a/map', classRef, 'options', 'Mappa del kit', [option('a', 'Mappa vecchia')],
    {parentChoiceId: parent.id, parentOptionId: 'a'});
  const html = markup(0, [parent, child], {[parent.id]: ['a']});
  assert.doesNotMatch(html, /Ramo legacy|Mappa vecchia/);
});

test('the proficiency stage uses the projected category before catalog details arrive', () => {
  const distilling = reference('proficiency.atlas.distilling');
  const training = group('tool-training', background, 'proficiencies', 'Scegli uno strumento', [
    option('distilling', 'Distillazione', [{kind: 'proficiency', entry: distilling, proficiencyCategory: 'artisan-tool'}]),
  ]);
  for (const choices of [{}, {'tool-training': ['distilling']}]) {
    const html = markup(2, [training], choices);
    assert.match(html, /<h3\b[^>]*>Strumenti<\/h3>[\s\S]*Scegli uno strumento/);
    assert.doesNotMatch(html, /Altre competenze/);
  }
});
