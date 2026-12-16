ALTER TABLE grimoria.combat_creature_action_results
    ADD COLUMN within_five_feet boolean,
    ADD COLUMN retaliation_witness jsonb;

ALTER TABLE grimoria.narrative_roll_targets ADD COLUMN retaliation_witness jsonb;

-- A physical attack roll linked to HP is settled once, even when it opens no
-- retaliation. The damage command and its resulting offers commit together.
CREATE TABLE grimoria.combat_narrative_attack_damage (
    roll_id uuid PRIMARY KEY REFERENCES grimoria.narrative_rolls ON DELETE CASCADE,
    encounter_id uuid NOT NULL REFERENCES grimoria.combat_encounters ON DELETE CASCADE,
    command_id uuid NOT NULL
);

CREATE TABLE grimoria.combat_creature_retaliations (
    id uuid PRIMARY KEY,
    encounter_id uuid NOT NULL REFERENCES grimoria.combat_encounters ON DELETE CASCADE,
    source_participant_id uuid NOT NULL,
    target_participant_id uuid NOT NULL,
    origin_kind text NOT NULL CHECK (origin_kind IN ('creatureHit','narrativeHit','contact')),
    origin_id uuid NOT NULL,
    visit integer NOT NULL CHECK (visit > 0),
    capability_id text NOT NULL,
    title text NOT NULL,
    damage jsonb NOT NULL CHECK (jsonb_typeof(damage)='object'),
    damage_result_id uuid UNIQUE REFERENCES grimoria.combat_creature_action_results(id) ON DELETE CASCADE,
    UNIQUE (encounter_id, source_participant_id, target_participant_id, origin_kind, origin_id, capability_id),
    CHECK (source_participant_id<>target_participant_id)
);
CREATE INDEX combat_creature_retaliation_pending
    ON grimoria.combat_creature_retaliations(encounter_id)
    WHERE damage_result_id IS NULL;
