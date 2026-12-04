import assert from 'node:assert/strict';
import test from 'node:test';
import { campaignNavigation, campaignPages, latestRequest, revealTargets } from '../src/campaigns/view.ts';

const player = {role: 'player', capabilities: {invitePlayers: false, inviteDungeonMasters: false, revokeMembers: false, manageLiveSession: false}};
const dm = {role: 'dm', capabilities: {invitePlayers: true, inviteDungeonMasters: true, revokeMembers: true, manageLiveSession: true}};
const assets = {page: 'assets', available: true};

function pageIds(campaign, modules = []) {
  return campaignPages(campaign, modules).map(page => page.id);
}

test('changing from a Dungeon Master campaign to a player campaign removes administration pages', () => {
  assert.deepEqual(pageIds(dm, [assets]), ['live', 'combat', 'characters', 'people', 'invites', 'assets', 'settings', 'audit']);
  assert.deepEqual(pageIds(player, [assets]), ['live', 'characters', 'people', 'assets']);
});

test('assets navigation follows module availability and invites follow campaign capabilities', () => {
  const restrictedDm = {...dm, capabilities: player.capabilities};
  assert.deepEqual(pageIds(restrictedDm, [{...assets, available: false}]), ['live', 'combat', 'characters', 'people', 'settings', 'audit']);
  assert.equal(pageIds(dm, [{...assets, page: null}]).includes('assets'), false);
});

test('compendium navigation follows the enabled campaign module for either role', () => {
  const catalog = {page: 'compendium', available: true};
  for (const role of [dm, player]) {
    assert.ok(pageIds(role, [catalog]).includes('compendium'));
    assert.equal(pageIds(role, [assets, {...catalog, available: false}]).includes('compendium'), false);
  }
});

test('player campaign bar offers the authorized sheet without routing upcoming features to other modules', () => {
  const {primary, secondary} = campaignNavigation(player, [assets]);
  assert.deepEqual(primary.map(({label, id}) => [label, id]), [
    ['Scheda', 'characters'], ['Mappa', null], ['RTDungeon', null], ['Live', null],
  ]);
  assert.deepEqual(secondary.map(({id}) => id), ['live', 'people', 'assets']);
  assert.equal(secondary.find(({id}) => id === 'live')?.label, 'Sessione');
});

test('Dungeon Master campaign bar lists operational modules and keeps administration in secondary navigation', () => {
  const enabled = [assets, {page: 'compendium', available: true}];
  const {primary, secondary} = campaignNavigation(dm, enabled);
  assert.deepEqual(primary.map(({id}) => id), ['live', 'combat', 'characters', 'people', 'assets', 'compendium']);
  assert.deepEqual(secondary.map(({id}) => id), ['invites', 'settings', 'audit']);
  const restricted = {...dm, capabilities: player.capabilities};
  assert.deepEqual(campaignNavigation(restricted, []).secondary.map(({id}) => id), ['settings', 'audit']);
});

test('name disclosure offers only current targets, without needing private character identities', () => {
  assert.deepEqual(revealTargets([
    {accountId: 'owner', displayName: 'Viandante', revealTargetId: 'self-opaque'},
    {accountId: 'inactive', displayName: 'Goccia'},
    {accountId: 'recipient', displayName: 'L’Ombra', revealTargetId: 'opaque'},
  ], 'owner'), [{id: 'opaque', label: 'L’Ombra'}]);
});

test('a refresh invalidates older pending reads even when fetch ignores abort', () => {
  const requests = latestRequest();
  const opening = requests.begin();
  const authorized = requests.begin();
  assert.equal(opening.signal.aborted, true);
  assert.equal(opening.current(), false);
  assert.equal(authorized.current(), true);
  requests.cancel();
  assert.equal(authorized.signal.aborted, true);
  assert.equal(authorized.current(), false);
});

test('RTDungeon and Live share the enabled narrative module while Sessione stays independently reachable', () => {
  const narrative = {page:'rtdungeon', available:true};
  const {primary,secondary} = campaignNavigation(player,[narrative]);
  assert.deepEqual(primary.map(p=>p.id),['characters',null,'rtdungeon','program']);
  assert.ok(secondary.some(p=>p.label==='Sessione'));
  assert.ok(campaignNavigation(dm,[narrative]).primary.some(p=>p.id==='rtdungeon'));
  assert.ok(!campaignPages(dm,[narrative]).some(p=>p.id==='program'));
});
