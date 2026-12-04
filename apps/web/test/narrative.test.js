import assert from 'node:assert/strict';
import test from 'node:test';
import { blankContent, contentPayload, forcedNotice } from '../src/narrative/model.ts';
import { createNarrativeSession } from '../src/narrative/drafts.ts';

test('only eligible forced notices interrupt, ordered by priority then original time and identity', () => {
  const first = { id: 'a', mode: 'forced_dialog', priority: 2, createdAt: '2026-01-02T00:00:00Z' };
  const notices = [
    { ...first, id: 'hidden', mode: 'normal', priority: 50 },
    { ...first, id: 'deferred', deferred: true, priority: 40 },
    { ...first, id: 'b' },
    { ...first, id: 'later', createdAt: '2026-01-03T00:00:00Z' },
    first,
  ];
  assert.equal(forcedNotice(notices).id, 'a');
  const live = { ...first, id: 'live', mode: 'forced_live', priority: 3 };
  assert.equal(forcedNotice([...notices, live]).id, 'live');
  assert.equal(forcedNotice(notices.slice(0, 2)), undefined);
});

test('the draft buffer survives a reconnect only within the same authorized membership and character', () => {
  const session = createNarrativeSession();
  const first = session.select('table:alice:epoch-1:character-a');
  first.totals.set('roll', { active: 'character-a', value: -3 });
  first.chatText.set('thread', 'Una risposta in preparazione');
  first.engineAnswers.set('run//activation', { value: 'Bozza sotto il sigillo', signature: '[null,null]' });
  assert.equal(session.select('table:alice:epoch-1:character-a'), first);
  const differentCharacter = session.select('table:alice:epoch-1:character-b');
  assert.equal(differentCharacter.totals.size, 0);
  assert.equal(differentCharacter.engineAnswers.size, 0);
  assert.equal(session.select('table:alice:epoch-2:character-a').chatText.size, 0);
});

test('publishing sends content identifiers, excluding private filenames and projected reference titles', () => {
  const content = {
    ...blankContent(),
    title: ' La missiva ',
    markdown: 'Un appunto',
    assets: [{ id: 'map', name: 'Titolo privato' }],
    references: [
      { type: 'compendium', entryId: 'spell', releaseId: 'v1', revision: 2, title: 'Nome consultabile' },
    ],
  };
  assert.deepEqual(contentPayload(content), {
    title: 'La missiva',
    kind: 'markdown',
    markdown: 'Un appunto',
    assetIds: ['map'],
    references: [{ type: 'compendium', entryId: 'spell', releaseId: 'v1', revision: 2 }],
  });
});
