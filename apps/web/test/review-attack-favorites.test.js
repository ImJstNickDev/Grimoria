import assert from 'node:assert/strict';
import test from 'node:test';
import {
  defaultFavoriteIds, favoriteAttackParts, findAttackFavorite, getAttackFavorites, isAttackFavoriteEligible,
} from '../review/runtime/favorites.ts';

test('only weapons, offensive cantrips and offensive traits qualify as attack favorites', () => {
  for (const [candidate, expected] of [
    [{ kind: 'weapon' }, true],
    [{ kind: 'item' }, false],
    [{ kind: 'spell', level: 0, offensive: true }, true],
    [{ kind: 'spell', level: 0, offensive: false }, false],
    [{ kind: 'spell', level: 2, offensive: true }, false],
    [{ kind: 'trait', offensive: true }, true],
    [{ kind: 'trait', offensive: false }, false],
  ]) {
    assert.equal(isAttackFavoriteEligible(candidate), expected);
  }
});

test('the favorite projection discards duplicates, unavailable entries and ineligible names', () => {
  const saved = ['spine-della-bruma', 'bastone-ferrato', 'spine-della-bruma', 'deflagrazione-occulta', 'Amuleto della Brace', 'Raggio lunare'];
  assert.deepEqual(getAttackFavorites(saved).map(({ id }) => id), ['spine-della-bruma', 'bastone-ferrato']);
  assert.deepEqual(getAttackFavorites(saved, true).map(({ id }) => id), ['spine-della-bruma', 'bastone-ferrato', 'deflagrazione-occulta']);
  assert.deepEqual(getAttackFavorites([]), []);
  assert.equal(getAttackFavorites(defaultFavoriteIds).length, 3);
});

test('source lookups distinguish attack bonuses from saving throw DCs', () => {
  const staff = findAttackFavorite('Bastone ferrato');
  const briars = findAttackFavorite('Spine della Bruma');
  assert.deepEqual(favoriteAttackParts(staff), [
    { label: 'A colpire', value: '+3' },
    { label: 'Danno', value: '1d6 contundente' },
  ]);
  assert.deepEqual(favoriteAttackParts(briars), [
    { label: 'Tiro salvezza', value: 'CD 15 · Costituzione' },
    { label: 'Danno', value: '2d6 veleno' },
  ]);
});
