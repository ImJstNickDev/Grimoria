-- A physical result remains attached to its original target. HP applies and
-- receipts the result in its normal transaction, with no encounter write lock.
CREATE TABLE grimoria.combat_creature_action_results (
    id uuid PRIMARY KEY,
    encounter_id uuid NOT NULL REFERENCES grimoria.combat_encounters ON DELETE CASCADE,
    source_participant_id uuid NOT NULL,
    target_participant_id uuid NOT NULL,
    target_character_id uuid,
    action_id text NOT NULL,
    damage jsonb NOT NULL CHECK (jsonb_typeof(damage)='array' AND jsonb_array_length(damage)>0),
    critical boolean NOT NULL,
    attack_mode text CHECK (attack_mode IN ('melee','ranged')),
    attack_source jsonb NOT NULL CHECK (attack_source IN
        ('"meleeWeapon"','"rangedWeapon"','"spellAttack"','"otherAttack"','"notAttack"')),
    applied_command_id uuid,
    CHECK ((attack_mode IS NULL) = (attack_source = '"notAttack"')),
    CHECK (length(action_id) BETWEEN 1 AND 80)
);
CREATE INDEX combat_creature_action_results_encounter
    ON grimoria.combat_creature_action_results (encounter_id, target_participant_id);
