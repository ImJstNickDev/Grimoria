import assert from 'node:assert/strict';
import test from 'node:test';
import { createProfileDraftStore } from '../src/game/profile-draft.ts';

const owner = {campaignId: 'campaign', accountId: 'owner', characterId: 'active'};
const draft = {membershipEpoch: 'enrolled', changes: {eyes: 'Ambra', bonds: undefined}};

test('a remounted owner can recover only their typed patch for the same character and enrollment', () => {
  const store = createProfileDraftStore(() => owner);
  store.write('active', draft);
  assert.equal(store.has('other'), false);
  assert.deepEqual(store.read('active', 'enrolled'), draft);
  store.clear();
  assert.equal(store.read('active', 'enrolled'), undefined);
});

test('an enrollment change discards the old draft even when the owner and character match', () => {
  const store = createProfileDraftStore(() => owner);
  store.write('active', draft);
  assert.equal(store.read('active', 'rejoined'), undefined);
  assert.equal(store.has('active'), false);
});

test('campaign, character and viewer changes discard the typed patch before any later return', () => {
  for (const scope of [
    {...owner, campaignId: 'elsewhere'}, {...owner, accountId: 'other'}, {...owner, characterId: 'other'},
  ]) {
    let current = owner;
    const store = createProfileDraftStore(() => current);
    store.write('active', draft);
    current = scope;
    store.restrict();
    current = owner;
    assert.equal(store.read('active', 'enrolled'), undefined);
  }
});
