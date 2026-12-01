import assert from 'node:assert/strict';
import test from 'node:test';
import { entryIdentifier, originReleaseIds, publicationRequest } from '../src/catalog/homebrew/model.ts';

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

test('inherited illustration locales join the manual languages without declaring client assets', () => {
  const request = publicationRequest([
    {id: 'variant', version: 1, entry: {
      translations: {en: {name: 'Mist'}},
      illustrations: [{path: 'assets/mist.png', alt: {en: 'Blue mist.', it: 'Nebbia blu.'}}],
    }},
  ], {id: 'mist', name: 'Mist', version: '1.0.0', scope: 'campaign', sources: [], dependencies: []});
  assert.deepEqual(request.manifest.languages, ['en', 'it']);
  assert.equal(Object.hasOwn(request.manifest, 'assets'), false);
  assert.deepEqual(request.drafts, [{id: 'variant', version: 1}]);
});

test('copies of unpublished variants retain the exact catalog-origin dependency', () => {
  assert.deepEqual([...originReleaseIds([
    {provenance: {catalogOrigin: {entryId: 'rule.base.mist', releaseId: 'first-release'}}},
    {provenance: {releaseId: 'second-release'}},
    {provenance: {draftId: 'an-unpublished-original'}},
    {provenance: {releaseId: 'first-release'}},
  ])], ['first-release', 'second-release']);
});
