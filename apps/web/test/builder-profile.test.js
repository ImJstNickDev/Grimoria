import assert from 'node:assert/strict';
import test from 'node:test';
import { renderBackstory } from '../src/builder/profile-markdown.ts';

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
