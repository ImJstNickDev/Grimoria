import assert from 'node:assert/strict';
import test from 'node:test';
import {
  dataSchema, defaultData, editableKinds, fieldLabel, initialValue, moveRow, objectFields,
  optionLabel, progressPreview, resolveSchema, tableWithColumns, updateProperty, variantIndex, variants,
} from '../src/catalog/homebrew/fields/schema.ts';

test('new spell draft has typed casting and duration fields', () => {
  const spell = defaultData('spell');
  assert.equal(typeof spell.level, 'number');
  assert.equal(typeof spell.castingTime, 'object');
  assert.equal(typeof spell.range.kind, 'string');
  assert.equal(typeof spell.duration.kind, 'string');
  assert.equal(typeof spell.concentration, 'boolean');
  assert.ok(editableKinds.includes('spell'));
  assert.ok(!editableKinds.includes('reference'));
});

test('moving an ordered table row preserves every row and the original draft', () => {
  const rows = [{ text: 'Prima' }, { text: 'Seconda' }, { text: 'Terza' }];
  assert.deepEqual(moveRow(rows, 1, -1), [{ text: 'Seconda' }, { text: 'Prima' }, { text: 'Terza' }]);
  assert.deepEqual(moveRow(rows, 2, 1), rows);
  assert.deepEqual(rows, [{ text: 'Prima' }, { text: 'Seconda' }, { text: 'Terza' }]);
});

test('progression preview groups the actual feature references by displayed level', () => {
  assert.deepEqual(progressPreview({
    levels: [
      {
        level: 3,
        features: [{ target: 'feature.synthetic.third' }],
        resources: [{ target: 'resource.synthetic.first' }],
        grants: [{ kind: 'rule', description: 'Un vantaggio narrativo' }],
        choices: [{ id: 'mestiere', min: 1, max: 1, options: [] }],
      },
      { level: 1, features: [{ target: 'feature.synthetic.first' }] },
    ],
  }), [
    { level: 1, references: ['feature.synthetic.first'], descriptions: [] },
    {
      level: 3,
      references: ['feature.synthetic.third', 'resource.synthetic.first'],
      descriptions: ['Un vantaggio narrativo', 'Scelta mestiere (1)'],
    },
  ]);
});

test('adding or removing a column keeps ordered cell values aligned with their headers', () => {
  const table = { columns: ['Esito', 'Premio'], rows: [{ cells: ['Tre', 'Spilla'], roll: { min: 3, max: 3 } }] };
  const expanded = tableWithColumns(table, ['Esito', 'Premio', 'Dettagli'], [0, 1, -1]);
  assert.deepEqual(expanded.rows, [{ cells: ['Tre', 'Spilla', ''], roll: { min: 3, max: 3 } }]);
  assert.deepEqual(tableWithColumns(expanded, ['Premio', 'Dettagli'], [1, 2]).rows, [
    { cells: ['Spilla', ''], roll: { min: 3, max: 3 } },
  ]);
  assert.deepEqual(table.rows[0].cells, ['Tre', 'Spilla']);
});

test('area forms identify cones by shape even though another branch shares orientation', () => {
  const area = resolveSchema(dataSchema('spell').properties.area);
  const choices = variants(area);
  const wall = { shape: 'wall', origin: 'caster', orientation: 'direction', lengthFeet: 5, widthFeet: 5, heightFeet: 5 };
  assert.deepEqual(initialValue(choices[variantIndex(wall, choices)]), {
    shape: 'wall', origin: 'caster', orientation: 'direction', lengthFeet: 1, widthFeet: 1, heightFeet: 1,
  });
});

test('creature damage forms find and initialize the fixed damage variant', () => {
  const damage = resolveSchema(dataSchema('weapon').properties.damage.items);
  const choices = variants(damage);
  const fixed = { fixed: 1, type: { target: 'damage-type.synthetic.blunt' } };
  const choice = choices[variantIndex(fixed, choices)];
  assert.deepEqual(Object.keys(choice.properties).sort(), ['fixed', 'type']);
  assert.ok(Object.hasOwn(initialValue(choice), 'fixed'));
});

test('adding a feat choice does not preselect all eligible feats', () => {
  const level = resolveSchema(dataSchema('class').properties.levels.items);
  const featChoice = resolveSchema(level.properties.featChoices.items);
  assert.deepEqual(initialValue(featChoice), { id: '' });
  assert.equal(variants(featChoice).length, 0);
  const restricted = { id: 'iniziale', categories: ['origin'], entries: [{ target: 'feat.synthetic.extra' }] };
  assert.deepEqual(updateProperty(restricted, 'anyEligible', undefined), restricted);
  assert.deepEqual(updateProperty({...restricted, anyEligible: true}, 'anyEligible', undefined), restricted);
  assert.deepEqual(updateProperty(restricted, 'anyEligible', true), {...restricted, anyEligible: true});
});

test('replacement reference proposals follow the replacement kind and keep the base schema', () => {
  const level = resolveSchema(dataSchema('class').properties.levels.items);
  const replacement = resolveSchema(level.properties.replacements.items);
  assert.equal(initialValue(replacement).kind, 'feat');
  const baseTarget = replacement.properties.options.items.properties.entry.properties.target;
  for (const kind of ['feat', 'spell']) {
    const scoped = Object.fromEntries(objectFields(replacement, { kind }));
    const target = scoped.options.items.properties.entry.properties.target;
    assert.deepEqual(target['x-target-kinds'], [kind]);
    assert.equal(target.pattern, baseTarget.pattern);
    assert.deepEqual(scoped.options.items.required, ['id', 'entry']);
    assert.ok(scoped.options.items.properties.prerequisites);
  }
  assert.deepEqual(baseTarget['x-target-kinds'], ['feat', 'spell']);
});

test('spellcasting offers either regular slots or pact slots and can repair legacy conflicts', () => {
  for (const kind of ['class', 'subclass']) {
    const spellcasting = resolveSchema(dataSchema(kind).properties.spellcasting);
    assert.deepEqual(initialValue(spellcasting.properties.contribution), { divisor: 1, rounding: 'up' });
    const names = value => objectFields(spellcasting, value).map(([field]) => field);
    assert.ok(names({}).includes('slots') && names({}).includes('pact'));
    assert.ok(names({ pact: {} }).includes('pact') && !names({ pact: {} }).includes('slots'));
    assert.ok(names({ slots: [] }).includes('slots') && !names({ slots: [] }).includes('pact'));
    assert.ok(names({ slots: [], pact: {} }).includes('slots') && names({ slots: [], pact: {} }).includes('pact'));
  }
});

test('mechanical fields and their enum values have Italian labels', () => {
  assert.equal(fieldLabel('multiclassChoices'), 'Scelte multiclasse');
  assert.equal(fieldLabel('featChoices'), 'Scelte di talenti');
  assert.equal(fieldLabel('count', 'pact'), 'Numero di slot del patto');
  assert.equal(optionLabel('up'), 'Per eccesso');
  assert.equal(optionLabel('down'), 'Per difetto');
  assert.equal(optionLabel('feat'), 'Talento');
  assert.equal(optionLabel('spell'), 'Incantesimo');
});
