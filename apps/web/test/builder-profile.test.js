import assert from 'node:assert/strict';
import test from 'node:test';
import { editBackstory, renderBackstory } from '../src/builder/profile-markdown.ts';
import { convertMeasure, formatMeasure, formatProfileDetail, parseMeasure, profileValidationError } from '../src/builder/profile.ts';

test('a backstory renders separate paragraphs, emphasis and both kinds of list', () => {
  const html = renderBackstory('Era **notte**.\n\n- Prima *luce*\n- Poi silenzio\n\n1. Partenza\n2. Ritorno');
  assert.match(html, /<p>Era <strong>notte<\/strong>\.<\/p>/);
  assert.match(html, /<ul>\s*<li>Prima <em>luce<\/em><\/li>/);
  assert.match(html, /<ol>\s*<li>Partenza<\/li>/);
});

test('a backstory treats HTML and external references as inert text', () => {
  const html = renderBackstory([
    '<img src="https://example.test/hidden.png">',
    '&lt;script&gt;plain text&lt;/script&gt;',
    '[Testo](https://example.test/page)',
    '![Immagine](https://example.test/preview.png)',
    '<https://example.test/direct>',
  ].join('\n\n'));
  assert.doesNotMatch(html, /<(?:a|img|script)\b/i);
  assert.match(html, /&lt;img/);
  assert.match(html, /&lt;script&gt;plain text&lt;\/script&gt;/);
  assert.match(html, /Testo/);
});

test('profile measurements use an explicit unit and the locale decimal separator', () => {
  assert.equal(parseMeasure('0', 'age', 'it'), 0);
  assert.equal(parseMeasure('1,5', 'age', 'it'), null);
  assert.equal(parseMeasure('0', 'height', 'it'), null);
  assert.equal(parseMeasure(' 72,5 ', 'weight', 'it'), 72.5);
  assert.equal(parseMeasure('72.5', 'weight', 'it'), null);
  assert.equal(parseMeasure('72.5', 'weight', 'en'), 72.5);
  assert.equal(parseMeasure('Infinity', 'weight', 'en'), null);
  assert.equal(parseMeasure('9'.repeat(310), 'height', 'it'), null);
  assert.equal(parseMeasure('', 'age', 'it'), undefined);
  const height = { value: 177.8, unit: 'cm' };
  const imperial = convertMeasure(height, 'in');
  assert.ok(Math.abs(imperial.value - 70) < 1e-10);
  assert.equal(imperial.unit, 'in');
  assert.equal(formatMeasure(height, 'it'), '177,8 cm');
  assert.equal(formatMeasure(height, 'en'), '177.8 cm');
  assert.deepEqual(height, { value: 177.8, unit: 'cm' });
  assert.equal(formatMeasure({ value: 0, unit: 'year' }, 'it'), '0 anni');
  assert.equal(formatMeasure({ value: 1, unit: 'year' }, 'en'), '1 year');
});

test('neutral, empty and legacy narrative values remain distinct', () => {
  assert.equal(formatProfileDetail({ code: 'neutral' }, 'it'), 'Neutrale puro');
  assert.equal(formatProfileDetail({ code: 'neutral' }, 'en'), 'True neutral');
  assert.equal(formatProfileDetail(undefined, 'it'), '');
  assert.equal(formatProfileDetail('neutral', 'it'), 'neutral');
  assert.equal(formatProfileDetail('  segue soltanto il suo giuramento  ', 'it'), '  segue soltanto il suo giuramento  ');
});

test('biography commands act on a selection and return a useful cursor range', () => {
  assert.deepEqual(editBackstory('Era notte.', 4, 9, 'strong'), {
    value: 'Era **notte**.', start: 6, end: 11,
  });
  assert.deepEqual(editBackstory('Era .', 4, 4, 'emphasis'), {
    value: 'Era **.', start: 5, end: 5,
  });
  assert.deepEqual(editBackstory('Una lanterna\nUna lettera\nIl ritorno', 0, 24, 'list'), {
    value: '- Una lanterna\n- Una lettera\nIl ritorno', start: 2, end: 28,
  });
  const result = editBackstory('Il ritorno', 0, 0, 'heading');
  assert.deepEqual(result, { value: '## Il ritorno', start: 3, end: 3 });
  assert.match(renderBackstory(result.value), /<h2>Il ritorno<\/h2>/);
});

test('local write validation accepts optional and mixed profiles and flags bad fields', () => {
  assert.equal(profileValidationError(undefined), '');
  assert.equal(profileValidationError({ age: { value: 0, unit: 'year' }, height: 'alto come una porta' }), '');
  assert.match(profileValidationError({ height: { value: 184.5, unit: 'lb' } }), /altezza/);
  assert.match(profileValidationError({ alignment: { code: 'Nessuno' } }), /allineamento/);
  assert.match(profileValidationError({ backstory: 'Prima\0riga' }), /Storia personale/);
});
