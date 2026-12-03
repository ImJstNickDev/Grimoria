import assert from 'node:assert/strict';
import test from 'node:test';
import { getReviewEffects } from '../review/runtime/effects-fixture.ts';
import { checkTotal, getStatChecks, getStatDetails } from '../review/runtime/fixture.ts';

const part = (detail, label) => detail.parts.find(value => value.label === label)?.value;
const effect = (detail, source) => detail.parts.find(value => value.label.includes(source))?.value;

test('the multiclass card and details use trained Perception without the absent feat', () => {
  for (const [multiclass, active, passive, investigation] of [[false, 10, 20, '+4'], [true, 7, 17, '+1']]) {
    const stats = getStatChecks(multiclass);
    const details = getStatDetails(multiclass);
    assert.equal(checkTotal(stats.skills.find(skill => skill.name === 'Percezione')), active);
    assert.equal(stats.passivePerception, passive);
    assert.equal(part(details.Percezione, 'Bonus effettivo'), `+${active}`);
    assert.equal(part(details['Percezione passiva'], 'Valore effettivo'), String(passive));
    assert.equal(part(details.Indagare, 'Bonus effettivo'), investigation);
    assert.equal(details.Percezione.source.includes('Esperto di Abilità'), !multiclass);
  }
});

test('raw scores and untrained checks retain synthetic sheet provenance', () => {
  const details = getStatDetails(false);
  for (const name of ['Forza', 'Costituzione', 'Destrezza', 'Intelligenza', 'Saggezza', 'Carisma']) {
    assert.match(details[name].source, /Scheda sintetica di Iria Valcorvo/);
    assert.match(part(details[name], 'Calcolo'), /punteggio − 10/);
  }
  assert.equal(part(details.Atletica, 'Senza competenza'), '+0');
  assert.match(details.Atletica.source, /Scheda sintetica di Iria Valcorvo/);
});

test('situational Perception and save effects appear only where their conditions can apply', () => {
  const details = getStatDetails(false, getReviewEffects('many'));
  assert.equal(part(details.Percezione, 'Bonus effettivo'), '+10');
  assert.equal(part(details['Percezione passiva'], 'Valore effettivo'), '20');
  assert.match(effect(details['Percezione passiva'], 'Infuso della veglia'), /\+2.*durante la marcia/);
  assert.match(effect(details.Percezione, 'Decotto di erba lunaria'), /visiva.*segnavia.*foschia/);
  assert.match(effect(details['Percezione passiva'], 'Decotto di erba lunaria'), /visiva.*segnavia.*foschia.*valore passivo aumenta di 5/);
  assert.equal(effect(details.Percezione, 'Infuso della veglia'), undefined);
  assert.match(effect(details['Tiro salvezza di Forza'], 'Benedizione della quercia'), /contro spinte.*tocca terra/);
  assert.match(effect(details['Tiro salvezza di Costituzione'], 'Rito al Santuario della Bruma'), /freddo ambientale.*valico/);
  assert.match(effect(details['Tiro salvezza di Saggezza'], 'Dono dello spirito del guado'), /condizione Affascinato/);
  assert.equal(effect(details['Tiro salvezza di Costituzione'], 'Magia druidica di Iria'), undefined);
  assert.equal(effect(details['Tiro salvezza di Destrezza'], 'Benedizione della quercia'), undefined);
  assert.equal(effect(getStatDetails(false).Percezione, 'Decotto di erba lunaria'), undefined);
});
