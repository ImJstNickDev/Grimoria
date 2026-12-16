import assert from 'node:assert/strict';

export const vehicleFixtures = [
  { id: '10000000-0000-4000-8000-000000000031', name: 'Traghetto di carta', sceneId: 'near-dock', disposition: 'ally' },
  { id: '10000000-0000-4000-8000-000000000032', name: 'Chiusa di vetro', sceneId: 'outer-dock', disposition: 'enemy' },
];

export function createSceneVehicles(source) {
  const active = [];
  const applied = new Map();
  const profile = {
    crewComplement: 4, hull: { armorClass: 14, hitPoints: 70, damageThreshold: 12 },
    siegeWeapons: { 'deck-bolt': { crew: 2, armorClass: 13, hitPoints: 9, actionCycle: 'loadAimFire', attack: {
      modifier: 3, normalRangeFeet: 40, longRangeFeet: 80, averageDamage: 9,
      damage: [{ type: { target: 'damage-type.paper-tides.damagetype-piercing' }, dice: { count: 2, sides: 8 } }],
    } } },
  };
  return {
    project(role, view) { if (role === 'dm' && active.length) view.vehicles = structuredClone(active); },
    branches() { return vehicleFixtures.filter(row => !active.some(vehicle => vehicle.id === row.id))
      .map(row => ({ sceneId: row.sceneId, branchId: 'launch', quantity: 1, disposition: row.disposition, kind: 'introduceVehicle' })); },
    apply(role, command, revision) {
      assert.equal(role, 'dm');
      if (applied.has(command.commandId)) {
        assert.deepEqual(command, applied.get(command.commandId));
        return false;
      }
      assert.equal(command.expectedRevision, revision);
      const payload = command.payload;
      if (command.kind === 'chooseSceneBranch') {
        const row = vehicleFixtures.find(vehicle => vehicle.sceneId === payload.sceneId);
        assert.ok(row && !active.some(vehicle => vehicle.id === row.id));
        assert.deepEqual(payload, { source, sceneId: row.sceneId, branchId: 'launch' });
        active.push({ id: row.id, name: row.name, disposition: row.disposition, profile, hullHp: 70,
          weapons: { 'deck-bolt': { hp: 9, preparation: { stage: 'empty' } } } });
      } else if (command.kind === 'applyVehicleDamage') {
        const vehicle = active.find(row => row.id === payload.target.vehicleId);
        assert.ok(vehicle);
        const total = payload.parts.reduce((sum, part) => sum + part.amount, 0);
        if (payload.target.component.kind === 'hull') {
          if (total >= 12) vehicle.hullHp -= total;
        } else {
          vehicle.weapons[payload.target.component.weaponId].hp -= total;
        }
      } else {
        assert.equal(command.kind, 'operateSiegeWeapon');
        const vehicle = active.find(row => row.id === payload.vehicleId);
        assert.ok(vehicle && payload.availableCrew >= 2 && payload.actionAttested);
        const weapon = vehicle.weapons[payload.weaponId];
        const stage = weapon.preparation.stage;
        switch (payload.operation.kind) {
          case 'load':
            assert.equal(stage, 'empty');
            weapon.preparation = { stage: 'loaded' };
            break;
          case 'aim':
            assert.equal(stage, 'loaded');
            weapon.preparation = { stage: 'aimed', target: payload.operation.target };
            break;
          case 'fire': {
            assert.equal(stage, 'aimed');
            const victim = active.find(row => row.id === weapon.preparation.target.vehicleId);
            assert.equal(weapon.preparation.target.component.kind, 'hull');
            assert.ok(victim && payload.operation.damageTotal >= 12);
            victim.hullHp -= payload.operation.damageTotal;
            weapon.preparation = { stage: 'empty' };
            break;
          }
          default: assert.fail(`Unexpected scene vehicle operation ${payload.operation.kind}`);
        }
      }
      applied.set(command.commandId, command);
      return true;
    },
  };
}
