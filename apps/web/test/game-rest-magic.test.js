import assert from 'node:assert/strict';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { createServer } from 'vite';

test('a rest preparation updates spell casting for its class without removing spellbook or other class access', async t => {
  const vite = await createServer({root:fileURLToPath(new URL('../',import.meta.url)),configFile:false,
    server:{middlewareMode:true,ws:false,watch:null}});
  t.after(() => vite.close());
  const {spellsFor} = await vite.ssrLoadModule('/src/game/runtime/pages-model.ts');
  const pin = (entryId, fields) => ({entryId,packId:'test',packVersion:'1',revision:1,releaseId:'r',name:entryId,...fields});
  const mage = pin('Maga',{kind:'class',castingAbility:'intelligence'});
  const cleric = pin('Chierica',{kind:'class',castingAbility:'wisdom'});
  const spells = ['Libro','Nuovo','Sempre','Multiclasse','Trucchetto'].map((name,i) => pin(name,{kind:'spell',spellLevel:i===4?0:1}));
  const [book,current,fixed,multi] = spells;
  const grant = (source, entry) => ({source,benefit:{kind:'entry',entry}});
  const past = pin('Preparato ieri',{kind:'spell',spellLevel:1});
  const sheet = {mode:'guided',references:[mage,cleric,...spells,past],evaluation:{
    grants:[...spells.map(spell => grant(mage,spell)),grant(cleric,multi)],alwaysPreparedSpells:[{entry:fixed,class:mage}]}};
  const result = spellsFor(sheet,[],[{class:mage,prepared:[current]}]);
  const lookup = name => result.find(spell => spell.name === name);
  assert.equal(lookup('Libro').canUseSlot,false);
  assert.equal(lookup('Preparato ieri').canUseSlot,false);
  assert.equal(lookup('Nuovo').summary,'Preparato');
  assert.equal(lookup('Sempre').summary,'Sempre preparato');
  assert.equal(lookup('Multiclasse').canUseSlot,true);
  assert.equal(lookup('Trucchetto').canUseSlot,true);
});
