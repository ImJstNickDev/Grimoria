import assert from 'node:assert/strict';
import test from 'node:test';
import { entryIdentifier, publicationRequest } from '../src/catalog/homebrew/model.ts';

test('a generated entry ID retains the category and source namespace', () => {
  assert.equal(entryIdentifier('spell', 'local-fables', 'L’Éclat d’Azur'), 'spell.local-fables.l-eclat-d-azur');
});

test('a manual uses saved draft versions and derives languages across all selected entries', () => {
  const sources = [
    {id: 'fables', name: 'Fables', edition: 'system', family: 'fables'},
    {id: 'underworld', name: 'Underworld', edition: '2024', family: 'underworld'},
  ];
  const drafts = [
    {id: 'spell-draft', version: 3, entry: {source: 'fables', translations: {en: {name: 'Mist'}, it: {name: 'Nebbia'}}}},
    {id: 'item-draft', version: 7, entry: {source: 'underworld', translations: {it: {name: 'Pietra'}}}},
  ];
  assert.deepEqual(publicationRequest(drafts, {
    id: 'mist', name: 'Foggy Fables', version: '1.2.0', scope: 'campaign', sources,
    dependencies: [{id: 'base', version: '2.0.0'}],
  }), {
    drafts: [{id: 'spell-draft', version: 3}, {id: 'item-draft', version: 7}],
    scope: 'campaign',
    manifest: {
      schemaVersion: 1, id: 'mist', name: 'Foggy Fables', version: '1.2.0', sources,
      languages: ['en', 'it'], dependencies: [{id: 'base', version: '2.0.0'}],
    },
  });
});
