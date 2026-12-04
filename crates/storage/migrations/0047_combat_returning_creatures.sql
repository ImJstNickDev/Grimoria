-- A concluded encounter is an immutable source for a returning creature.
-- Consuming the source participation once prevents restoring an older copy later.
CREATE TABLE grimoria.combat_creature_returns (
    source_encounter_id uuid NOT NULL REFERENCES grimoria.combat_encounters ON DELETE CASCADE,
    participant_id uuid NOT NULL,
    encounter_id uuid NOT NULL REFERENCES grimoria.combat_encounters ON DELETE CASCADE,
    PRIMARY KEY (source_encounter_id, participant_id),
    CHECK (source_encounter_id <> encounter_id)
);
