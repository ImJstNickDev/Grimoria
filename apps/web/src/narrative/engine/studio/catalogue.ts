import { blankGraph, newBlock, type Block, type Graph, type Primitive, type Registry, type Variable } from '../graph.ts';

type Params = Block['params'];
export type Preset = { name: string; op: string; description: string; params: Params };
const options = [{ id: 'ponte', label: 'Il ponte' }, { id: 'guado', label: 'Il guado' }];
const testTotal = { variable: '', field: 'total', operator: 'gte', value: 15 };
const individualChoice = { title: 'Quale passaggio imbocchi?', options, kind: 'choice', mode: 'individual' };
const privateVote = { title: 'Dove attraversate il fiume?', options, kind: 'vote', mode: 'group', visibility: 'private', editable: true };
const arcaneSeal = { title: 'Il sigillo', secret: 'La luna ricorda.', animation: 'runes', mode: 'player' };
const cinematic = { forced: true, waitForCompletion: true };
export const presets: Preset[] = [
  { name: 'Prova di Percezione', op: 'roll', description: 'Un dado fisico per scorgere un dettaglio nascosto.', params: { title: 'Che cosa noti?', rollKind: 'skill', stat: 'perception', dc: 15 } },
  { name: 'Tiro salvezza su Saggezza', op: 'roll', description: 'Resistere a una presenza con un tiro fisico.', params: { title: 'Resisti al richiamo', rollKind: 'save', stat: 'wis', dc: 13 } },
  { name: 'Scelta individuale', op: 'prompt', description: 'Ogni personaggio sceglie la propria strada.', params: individualChoice },
  { name: 'Votazione privata', op: 'prompt', description: 'Il gruppo vota e può cambiare idea prima della chiusura.', params: privateVote },
  { name: 'Sigillo arcano', op: 'reveal', description: 'Il giocatore apre il sigillo per leggere il segreto.', params: arcaneSeal },
  { name: 'Reveal del Dungeon Master', op: 'reveal', description: 'Scegli quando mostrare l’informazione.', params: { title: 'Il nome celato', kind: 'identity', secret: 'La guardiana', mode: 'dm', animation: 'runes' } },
  { name: 'Conferma del Dungeon Master', op: 'wait', description: 'Il percorso attende il tuo segnale nel monitor.', params: { kind: 'dm' } },
  { name: 'Attendi la presentazione', op: 'publish', description: 'Seleziona una sequenza. Prosegui alla fine della timeline.', params: { waitForCompletion: true } },
  { name: 'Visione cinematografica', op: 'publish', description: 'Seleziona la sequenza da portare in Live.', params: cinematic },
  { name: 'Confronta il totale del tiro', op: 'branch', description: 'Seleziona una variabile di tiro e imposta la soglia.', params: { condition: testTotal } },
];
const aliases: Record<string, string> = { roll: 'dado dadi tiro percezione arcano salvezza abilità saggezza iniziativa', prompt: 'voto votazione domanda scelta risposta enigma', reveal: 'segreto rivelazione svelare sigillo', publish: 'media video immagine lettera documento sequenza cinematografica', branch: 'se altrimenti confronto', sync: 'convergenza gruppo ricongiungimento', gameAction: 'ricompensa ispirazione eroica oggetto anello valuta monete oro identificazione proprietà' };
export function searchPrimitive(item: Primitive, query: string, category = '') {
  const text = [item.label, item.description, category, aliases[item.id]].join(' ').toLocaleLowerCase('it');
  return query.toLocaleLowerCase('it').trim().split(/\s+/).every(word => text.includes(word));
}
function configured(registry: Registry, op: string, params: Params) {
  const definition = registry.primitives.find(p => p.id === op);
  if (!definition) throw new Error('Operazione indisponibile nel registro.');
  const node = newBlock(definition);
  return { ...node, params: { ...node.params, ...structuredClone(params) } };
}
export function configurePreset(item: Preset, registry: Registry) { return configured(registry, item.op, item.params); }

type Step = [key: string, op: string, params: Params, exits?: Record<string, string>];
type Template = { name: string; description: string; icon: string; variables?: Variable[]; steps: Step[] };
const document = (title: string, markdown: string) => ({ document: { kind: 'markdown', title, markdown, assetIds: [], references: [] } });
const end = (key = 'fine'): Step => [key, 'end', {}];
export const templates: Template[] = [
  { name: 'Lettera sigillata', icon: 'reveal', description: 'Una lettera in Diretta e un messaggio da aprire personalmente.', steps: [
    ['lettera','publish',document('Al calar della luna','Una busta di lino porta il tuo nome. La ceralacca trattiene un filo d’argento.'),{next:'sigillo'}],
    ['sigillo','reveal',{ ...arcaneSeal, title:'Il messaggio sotto la cera', secret:'Raggiungimi al vecchio ponte prima dell’alba.' },{next:'fine'}], end()] },
  { name:'Enigma', icon:'branch', description:'Una parola apre il passaggio. Chi sbaglia riceve un indizio.', variables:[{id:'parola',scope:'player',type:'text'}], steps:[
    ['domanda','prompt',{kind:'text',title:'Cammino senza piedi e ti seguo al sole. Chi sono?',variable:'parola'},{next:'verifica'}],
    ['verifica','branch',{condition:{variable:'parola',operator:'eq',value:'ombra'}},{yes:'premio',no:'indizio'}],
    ['premio','reveal',{title:'L’iscrizione',secret:'La porta si apre a occidente.',mode:'immediate'},{next:'fine'}],
    ['indizio','publish',document('Un indizio','Al buio scompaio.'),{next:'uscita'}], end(),end('uscita')] },
  { name:'Votazione del gruppo', icon:'prompt', description:'Un voto privato decide il prossimo tratto del viaggio.', steps:[
    ['voto','prompt',privateVote,{next:'fine','option:ponte':'ponte','option:guado':'guado'}],
    ['ponte','publish',document('Il ponte','Le corde scricchiolano sotto il primo passo.'),{next:'a'}],
    ['guado','publish',document('Il guado','Sul fondo scorgete le pietre bianche del sentiero.'),{next:'b'}],end(),end('a'),end('b')] },
  { name:'Porta magica', icon:'roll', description:'Una prova di Arcano apre un sigillo o risveglia la sentinella.', steps:[
    ['porta','publish',document('La porta del corvo','Nella pietra è inciso un corvo con un occhio chiuso.'),{next:'prova'}],
    ['prova','roll',{title:'Interpreta il sigillo',rollKind:'skill',stat:'arcana',dc:15,dcVisibility:'private'},{success:'sigillo',failure:'custode'}],
    ['sigillo','reveal',{title:'Il nome del corvo',secret:'Arath',animation:'runes',mode:'player'},{next:'a'}],
    ['custode','publish',document('Il custode','L’occhio si apre. Una voce chiede il tuo nome.'),{next:'b'}],end('a'),end('b')] },
  { name:'Visione cinematografica', icon:'publish', description:'Scegli una sequenza dalla Libreria e prepara il ritorno dalla visione.', steps:[
    ['visione','publish',cinematic,{next:'ritorno',interrupted:'sospesa'}],
    ['ritorno','publish',document('Il risveglio','L’ultimo riflesso si spegne. Sul tavolo rimane una piuma.'),{next:'fine'}],end(),end('sospesa')] },
  { name:'Scelte individuali', icon:'sync', description:'Due strade personali raggiungono un incontro comune.', steps:[
    ['scelta','prompt',individualChoice,{next:'raduno','option:ponte':'ponte','option:guado':'guado'}],
    ['ponte','publish',document('Dall’alto','Dalle assi scorgi una luce sulla riva.'),{next:'raduno'}],
    ['guado','publish',document('Sul fondo','Tra le pietre ritrovi una lanterna.'),{next:'raduno'}],
    ['raduno','sync',{},{next:'insieme'}],['insieme','publish',document('Sulla riva','Il gruppo si ritrova sotto i salici.'),{next:'fine'}],end()] },
  { name:'Ricompensa narrativa', icon:'gameAction', description:'Indaga sul forziere. Chi scopre il doppio fondo riceve un anello e 50 monete d’oro.',steps:[
    ['scrigno','publish',document('Il forziere','Il coperchio ha ceduto. Sul fondo, il velluto è consumato in un solo punto.'),{next:'indagine'}],
    ['indagine','roll',{title:'Esamina il fondo del forziere',rollKind:'skill',stat:'investigation',dc:15,dcVisibility:'private'},{success:'anello',failure:'indizio'}],
    ['anello','gameAction',{operation:'grantItem',reward:{kind:'grantItem',item:{name:'Anello d’argento',description:'Una pietra viola trattiene la luce.',secrets:[{field:'name',label:'Nome reale',value:'Anello della sentinella'}]},quantity:1,distribution:'each',reason:'Doppio fondo del forziere'}},{next:'monete'}],
    ['monete','gameAction',{operation:'grantCoins',reward:{kind:'grantCoins',coins:{gp:50},distribution:'each',reason:'Monete del forziere'}},{next:'fine'}],
    ['indizio','publish',document('Un indizio','Un filo di velluto è rimasto impigliato nella cerniera.'),{next:'uscita'}],end(),end('uscita')] },
];
export function instantiate(template: Template, registry: Registry): Graph {
  const nodes = template.steps.map(([, op, params]) => configured(registry, op, params));
  const ids = new Map(template.steps.map(([key], i) => [key, nodes[i].id]));
  const edges = template.steps.flatMap(([key,,, exits]) => Object.entries(exits ?? {}).map(([port, target]) => ({from:ids.get(key)!, port, to:ids.get(target)!})));
  return { ...blankGraph(), entry:nodes[0].id, nodes, edges, variables:structuredClone(template.variables ?? []) };
}
