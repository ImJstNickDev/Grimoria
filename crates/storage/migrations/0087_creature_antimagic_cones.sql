CREATE TABLE grimoria.creature_antimagic_cones (
    id uuid PRIMARY KEY,
    campaign_id uuid NOT NULL REFERENCES grimoria.campaigns(id) ON DELETE CASCADE,
    encounter_id uuid NOT NULL REFERENCES grimoria.combat_encounters(id) ON DELETE CASCADE,
    participant_id uuid NOT NULL,
    creature_release_id uuid NOT NULL,
    creature_entry_id text NOT NULL,
    creature_revision integer NOT NULL,
    field_release_id uuid NOT NULL,
    field_entry_id text NOT NULL,
    field_revision integer NOT NULL,
    name text NOT NULL,
    direction text NOT NULL CHECK (char_length(direction) BETWEEN 1 AND 160),
    visit integer NOT NULL,
    sighted boolean NOT NULL,
    eye_open boolean NOT NULL,
    blinded boolean NOT NULL,
    ended_at timestamptz,
    FOREIGN KEY (creature_release_id, creature_entry_id, creature_revision)
        REFERENCES grimoria.catalog_entries(release_id, entry_id, revision),
    FOREIGN KEY (field_release_id, field_entry_id, field_revision)
        REFERENCES grimoria.catalog_entries(release_id, entry_id, revision)
);

CREATE UNIQUE INDEX one_creature_cone_per_encounter_participant
    ON grimoria.creature_antimagic_cones(encounter_id, participant_id) WHERE ended_at IS NULL;

CREATE OR REPLACE VIEW grimoria.active_suppression_sources AS
    SELECT campaign_id, id FROM grimoria.character_concentrations WHERE ended_at IS NULL
    UNION ALL
    SELECT campaign_id, id FROM grimoria.environment_suppression_zones WHERE ended_at IS NULL
    UNION ALL
    SELECT campaign_id, id FROM grimoria.creature_antimagic_cones
    WHERE ended_at IS NULL AND (NOT sighted OR (eye_open AND NOT blinded));
