-- A corrected outcome keeps the visit when the attack was first resolved.
ALTER TABLE grimoria.narrative_roll_targets
    ADD COLUMN attack_observed_visit integer CHECK (attack_observed_visit >= 0);
UPDATE grimoria.narrative_roll_targets SET attack_observed_visit=0 WHERE attack_outcome IS NOT NULL;

CREATE TABLE grimoria.combat_creature_hit_reactions (
    id uuid PRIMARY KEY,
    encounter_id uuid NOT NULL REFERENCES grimoria.combat_encounters ON DELETE CASCADE,
    source_participant_id uuid NOT NULL,
    attacker_participant_id uuid NOT NULL,
    visit integer NOT NULL CHECK (visit > 0),
    ability_id text NOT NULL,
    profile jsonb NOT NULL CHECK (jsonb_typeof(profile)='object'),
    within_five_feet boolean,
    origin_kind text NOT NULL CHECK (origin_kind IN ('narrative','creature')),
    origin_id uuid NOT NULL,
    origin_revision integer,
    origin_character_id uuid,
    command_id uuid,
    attack_name text,
    damage_result_id uuid UNIQUE REFERENCES grimoria.combat_creature_action_results(id) ON DELETE CASCADE,
    UNIQUE (encounter_id, source_participant_id, ability_id, origin_kind, origin_id),
    CHECK (source_participant_id<>attacker_participant_id),
    CHECK ((origin_kind='narrative')=(origin_revision IS NOT NULL)),
    CHECK ((origin_kind='narrative')=(origin_character_id IS NOT NULL)),
    CHECK ((command_id IS NULL)=(attack_name IS NULL)),
    CHECK (damage_result_id IS NULL OR command_id IS NOT NULL)
);
CREATE INDEX combat_creature_hit_reactions_pending
    ON grimoria.combat_creature_hit_reactions(encounter_id,visit) WHERE command_id IS NULL;
CREATE INDEX combat_creature_hit_reactions_narrative
    ON grimoria.combat_creature_hit_reactions(origin_id,origin_character_id,origin_revision)
    WHERE origin_kind='narrative' AND command_id IS NULL;
