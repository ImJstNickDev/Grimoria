import assert from 'node:assert/strict';
import test from 'node:test';
import { choiceResolution, declarationParticipants, physicalRolls } from '../src/game/rest/model.ts';
import { conversionKey } from '../src/game/runtime/conversions.ts';

const row = (characterId, short = []) => ({characterId, name: characterId, revision: 3, short, long: []});
const roster = [row('A'), row('B', [{message: 'Requisito mancante', canOverride: true}]), row('C', [{canOverride: false}])];

test('wild resurgence uses the observed turn or the physical attestation from the offered choice', () => {
  const choice = {kind:'convertWildShape', conversions:[{id:'slotToWildShape',fromResourceId:'slot'}]};
  const expectedTurn = {encounterId:'encounter',participantId:'druid',actionRevision:4};
  assert.equal(choiceResolution(choice,{from:'slot'},false),null);
  assert.deepEqual(choiceResolution(choice,{from:'slot'},true),{
    kind:choice.kind, conversionId:'slotToWildShape', fromResourceId:'slot', confirmTurn:true,
  });
  choice.conversions[0].expectedTurn = expectedTurn;
  assert.deepEqual(choiceResolution(choice,{from:'slot'},false),{
    kind:choice.kind, conversionId:'slotToWildShape', fromResourceId:'slot', confirmTurn:false, expectedTurn,
  });
});

test('declared conversions distinguish destinations and relay the exact source and turn', () => {
  const source = {packId:'homebrew.atelier', packVersion:'1.0.0', entryId:'feature.atelier.sparks', revision:2};
  const option = {id:'declared', optionId:'refill', source, fromResourceId:'slot', toResourceId:'spark', requiresTurnAttestation:true};
  const other = {...option, toResourceId:'embers'};
  const choice = {kind:'convertResources', conversions:[option,other]};
  const fields = {from:conversionKey(other)};
  assert.notEqual(fields.from,conversionKey(option));
  assert.equal(choiceResolution(choice,fields,false),null);
  assert.deepEqual(choiceResolution(choice,fields,true),{kind:'convertResources',conversion:{
    source, optionId:'refill', fromResourceId:'slot', toResourceId:'embers', expectedTurn:undefined, confirmTurn:true,
  }});
  const expectedTurn = {encounterId:'encounter',participantId:'artisan',actionRevision:5};
  other.expectedTurn = expectedTurn;
  assert.deepEqual(choiceResolution(choice,fields,false),{kind:'convertResources',conversion:{
    source, optionId:'refill', fromResourceId:'slot', toResourceId:'embers', expectedTurn, confirmTurn:false,
  }});
});

test('the declaration uses current participants and only sends a reason where required', () => {
  assert.deepEqual(declarationParticipants(roster, 'short', ['A','B','removed'], {A:'old',B:' scelta del tavolo '}), [
    {characterId:'A', expectedRevision:3}, {characterId:'B', expectedRevision:3, overrideReason:'scelta del tavolo'},
  ]);
  assert.equal(declarationParticipants(roster, 'short', ['A','B'], {}), null);
  assert.equal(declarationParticipants(roster, 'short', ['A','C'], {C:'permesso'}), null);
  assert.equal(declarationParticipants(roster, 'short', [], {}), null);
});

test('physical dice preserve order and validate the printed faces and available count', () => {
  assert.deepEqual(physicalRolls(' 1, 8  3 ', 8, 3), [1,8,3]);
  for (const invalid of ['0','9','3.5','2e1','1 -2','1 2 3 4','x']) {
    assert.equal(physicalRolls(invalid, 8, 3), null);
  }
  assert.deepEqual(physicalRolls('', 8, 3), []);
});

test('a rest song accepts one natural physical result for the offered die', () => {
  const choice = {kind:'restSong',faces:10};
  for (const song of ['', '0', '11', '2 3']) {
    assert.equal(choiceResolution(choice,{song}),null);
  }
  assert.deepEqual(choiceResolution(choice,{song:'10'}),{kind:'restSong',result:10});
});

test('hit dice form preserves each physical result and validates a multiclass recovery budget', async () => {
  const {choiceResolution} = await import('../src/game/rest/model.ts');
  const dice = [{resourceId:'wizard',faces:6,current:1,maximum:3},{resourceId:'fighter',faces:10,current:2,maximum:4}];
  const spend = {kind:'spendHitDice', dice, constitutionModifier:-1};
  assert.deepEqual(choiceResolution(spend,{wizard:'5',fighter:'8 10'}), {kind:'spendHitDice',rolls:[
    {resourceId:'wizard',result:5},{resourceId:'fighter',result:8},{resourceId:'fighter',result:10},
  ]});
  assert.equal(choiceResolution(spend,{wizard:'7'}), null);
  const recover = {kind:'recoverHitDice', dice, limit:2};
  assert.equal(choiceResolution(recover,{wizard:'2',fighter:'1'}), null);
  assert.deepEqual(choiceResolution(recover,{wizard:'1',fighter:'1'}), {kind:'recoverHitDice',allocations:[
    {resourceId:'wizard',amount:1},{resourceId:'fighter',amount:1},
  ]});
});

test('Portent requires exactly the physical d20 results qualified for this character', async () => {
  const {choiceResolution} = await import('../src/game/rest/model.ts');
  const choice = {kind:'recordPortent',count:3};
  assert.equal(choiceResolution(choice,{portent:'17 19'}), null);
  assert.equal(choiceResolution(choice,{portent:'17 19 21'}), null);
  assert.deepEqual(choiceResolution(choice,{portent:'17 19 17'}),{kind:'recordPortent',results:[17,19,17]});
});

test('the conversion choice requires turn confirmation only when spending a slot', async () => {
  const {choiceResolution} = await import('../src/game/rest/model.ts');
  const choice = {kind:'convertWildShape',conversions:[{id:'slotToWildShape',fromResourceId:'slot',toResourceId:'wild'}]};
  assert.equal(choiceResolution(choice,{from:'slot'}),null);
  assert.deepEqual(choiceResolution(choice,{from:'slot'},true),
    {kind:'convertWildShape',conversionId:'slotToWildShape',fromResourceId:'slot',confirmTurn:true});
  assert.equal(choiceResolution(choice,{from:'removed'},true),null);
});

test('spell changes respect both class capacity and the one-spell replacement limit', async () => {
  const {validPreparation} = await import('../src/game/rest/model.ts');
  assert.equal(validPreparation(['a','b'],['b'],2,1),false);
  assert.equal(validPreparation(['a','b'],['b','c'],2,1),true);
  assert.equal(validPreparation(['a','b'],['c','d'],2,1),false);
  assert.equal(validPreparation(['a','b'],['a','b','c'],2,1),false);
  assert.equal(validPreparation(['a','b'],['c','d'],2),true);
});

test('a table exception applies an explicit reason to every selected character', () => {
  assert.deepEqual(declarationParticipants(roster,'short',['A','B'],{},'Deroga di durata'), [
    {characterId:'A', expectedRevision:3, overrideReason:'Deroga di durata'},
    {characterId:'B', expectedRevision:3, overrideReason:'Deroga di durata'},
  ]);
  assert.equal(declarationParticipants(roster,'short',['C'],{},'Deroga di durata'),null);
});

test('Sorcerous Restoration accepts a positive integer within the remaining entitlement', async () => {
  const {choiceResolution} = await import('../src/game/rest/model.ts');
  const choice = {kind:'recoverSorceryPoints',limit:3,resourceId:'sorcery'};
  for (const amount of ['','0','4','1.5']) assert.equal(choiceResolution(choice,{amount}),null);
  assert.deepEqual(choiceResolution(choice,{amount:'3'}),{kind:'recoverSorceryPoints',amount:3});
});

test('slot recovery uses the sum of spell levels and requires the declared activity', () => {
  const choice = {kind:'recoverSpellSlots', plan: {
    budget:3, attestation:'studiedSpellbook', slots:[
      {resourceId:'one',level:1,recoverable:2}, {resourceId:'two',level:2,recoverable:2},
    ],
  }};
  assert.equal(choiceResolution(choice,{one:'1',two:'1'}),null);
  assert.equal(choiceResolution(choice,{one:'2',two:'1'},true),null);
  assert.equal(choiceResolution(choice,{one:'3'},true),null);
  assert.deepEqual(choiceResolution(choice,{one:'1',two:'1'},true),{
    kind:'recoverSpellSlots',confirmed:true,allocations:[
      {resourceId:'one',amount:1},{resourceId:'two',amount:1},
    ],
  });
});

test('meditation confirmation has no editable balance or die roll', async () => {
  const {choiceResolution} = await import('../src/game/rest/model.ts');
  assert.deepEqual(choiceResolution({kind:'meditateForKi',amount:3,resourceId:'ki'},{amount:'99'}),{kind:'meditateForKi'});
});

test('Resourceful requests only the authoritative rest grant', async () => {
  const {choiceResolution} = await import('../src/game/rest/model.ts');
  assert.deepEqual(choiceResolution({kind:'grantResourceful'},{}),{kind:'grantResourceful'});
});


test('a rest choice can keep its current option and requires distinct temporary training', () => {
  const ref = entryId => ({packId:'demo.core',packVersion:'1.0.0',entryId,revision:1});
  const first = ref('equipment.demo.first');
  const second = ref('weapon.demo.second');
  const firstKey = 'demo.core/1.0.0/equipment.demo.first/1';
  const secondKey = 'demo.core/1.0.0/weapon.demo.second/1';
  const choice = {kind:'restChoice',plan:{
    current:'first',options:[{key:'first',reference:ref('option.demo.first')},{key:'second',reference:ref('option.demo.second')}],
    candidates:[{reference:first},{reference:second}],proficiencyCount:2,
  }};
  assert.equal(choiceResolution(choice,{}),null);
  assert.deepEqual(choiceResolution(choice,{},true),{kind:'restChoice',confirmed:true,option:'first',proficiencies:[]});
  assert.equal(choiceResolution(choice,{'training-0':firstKey},true),null);
  assert.equal(choiceResolution(choice,{'training-0':firstKey,'training-1':firstKey},true),null);
  assert.deepEqual(choiceResolution(choice,{restOption:'second','training-0':firstKey,'training-1':secondKey},true),
    {kind:'restChoice',confirmed:true,option:'second',proficiencies:[first,second]});
});
