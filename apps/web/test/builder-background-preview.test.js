import assert from 'node:assert/strict';
import test from 'node:test';
import { backgroundAlternatives, declaredBackgroundBenefits } from '../src/builder/background-preview.ts';

const reference = target => ({target});
const entry = (target, kind = 'entry') => ({kind, entry: reference(target)});
const increase = (ability, value = 1) => ({kind: 'modifier', modifier: {stat: `ability.${ability}`, operation: 'add', value}});
const group = (...options) => ({id: 'choices', min: 1, max: 1, options});
const link = (target, name) => ({target, name, releaseId: 'approved', packId: 'atlas', packVersion: '1.0.0', revision: 1});

const kit = 'item.atlas.kit';
const language = 'language.atlas.dwarven';
const skill = 'skill.atlas.charting';
const hidden = 'language.atlas.hidden';

test('declared benefits summarize nested ability, kit and language choices once', () => {
  const detail = {
    data: {
      grants: [entry(skill, 'proficiency')],
      choices: [
        group({id: 'split', choices: [group({id: 'split-score', grants: [increase('dex'), increase('str', 2)]})]},
          {id: 'spread', choices: [group({id: 'spread-score', grants: [increase('str'), increase('dex'), increase('wis')]})]}),
        group({id: 'travel', choices: [group({id: 'kit', grants: [entry(kit)]}, {id: 'language', entry: reference(language)})]}),
        group({id: 'language-again', grants: [entry(language, 'proficiency')]}),
      ],
    },
    links: [link(kit, 'Corredo'), link(language, 'Nanico'), link(skill, 'Cartografia')],
  };
  const preview = declaredBackgroundBenefits(detail);
  assert.deepEqual(preview.abilities, ['str', 'dex', 'wis']);
  assert.deepEqual([...preview.proficiency.granted], ['Cartografia']);
  assert.deepEqual([...preview.proficiency.alternatives], ['Nanico']);
  assert.equal(preview.equipment.hasChoice, true);
});

test('direct equipment and abilityOptions produce a preview without a kit choice', () => {
  const preview = declaredBackgroundBenefits({
    data: {equipment: [reference(kit)], abilityOptions: [{choose: 1, abilities: ['int', 'cha'], increase: 1}]},
    links: [link(kit, 'Corredo')],
  });
  assert.deepEqual(preview.abilities, ['int', 'cha']);
  assert.deepEqual([...preview.equipment.granted], ['Corredo']);
  assert.equal(preview.equipment.hasChoice, false);
});

test('choice targets absent from the authorized links never enter a preview', () => {
  const preview = declaredBackgroundBenefits({
    data: {choices: [group({id: 'private', label: 'Lingua segreta', entry: reference(hidden)})]},
    links: [link(language, 'Nanico')],
  });
  assert.deepEqual([...preview.proficiency.alternatives], []);
  assert.equal(preview.proficiency.hasChoice, false);
  assert.deepEqual(preview.abilities, []);
});

test('long lists expose three distinct names and retain every additional authorized alternative', () => {
  const links = ['Comune', 'Elfico', 'Nanico', 'Halfling', 'Gigante', 'Gnomesco', 'Orchesco']
    .map((name, index) => link(`language.atlas.language-${index}`, name));
  const preview = declaredBackgroundBenefits({
    data: {
      grants: [entry(links[0].target)],
      choices: [group(...links.map(({target}, index) => ({id: String(index), entry: reference(target)})))],
    },
    links,
  });
  assert.deepEqual(backgroundAlternatives(preview.proficiency), {
    visible: ['Elfico', 'Nanico', 'Halfling'],
    more: ['Gigante', 'Gnomesco', 'Orchesco'],
  });
});
