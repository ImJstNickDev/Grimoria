import assert from 'node:assert/strict';
import test from 'node:test';
import { migrationTargets, selectedMigrationRefs } from '../src/builder/migration.ts';

const old = {packId: 'core', packVersion: '1.0.0', entryId: 'old', revision: 1};
const current = {packId: 'core', packVersion: '2.0.0', entryId: 'old', revision: 2};
const retired = {...old, entryId: 'retired'};
const blocked = {...old, entryId: 'blocked'};
const upgrade = {id: 'selected', packId: 'core', version: '2.0.0', name: 'Manuale'};
const inactive = {id: 'historical', packId: 'core', version: '3.0.0', name: 'Manuale'};

test('migration targets are active versions of manuals already used by the sheet', () => {
  assert.deepEqual(migrationTargets([old, retired, current],
    {ruleset: '2024', releaseIds: ['selected'], available: [upgrade, inactive]}),
  [{packId: 'core', fromVersion: '1.0.0', toVersion: '2.0.0', name: 'Manuale'}]);
});

test('migration selection excludes retired and blocked entries and keeps exact original references', () => {
  assert.deepEqual(selectedMigrationRefs([
    {from: old, to: current, reason: null},
    {from: retired, to: null, reason: null},
    {from: blocked, to: current, reason: 'Missing required reference'},
  ], [0, 1, 2, 0]), [old]);
});
