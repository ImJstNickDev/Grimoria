-- A character can leave and return. Keep both windows so the encounter can
-- reference the original sheet events without a write on the sheet hot path.
CREATE TABLE grimoria.combat_character_participations (
    encounter_id uuid NOT NULL REFERENCES grimoria.combat_encounters ON DELETE CASCADE,
    participant_id uuid NOT NULL,
    character_id uuid NOT NULL REFERENCES grimoria.characters ON DELETE CASCADE,
    name text NOT NULL,
    joined_at timestamptz NOT NULL DEFAULT statement_timestamp(),
    left_at timestamptz,
    PRIMARY KEY (encounter_id, participant_id),
    CHECK (left_at IS NULL OR left_at >= joined_at)
);
CREATE UNIQUE INDEX combat_open_character_participation
    ON grimoria.combat_character_participations (encounter_id, character_id)
    WHERE left_at IS NULL;

-- A development database may already have an open encounter. Its current
-- roster is known as of migration time. Earlier participation is not inferred.
INSERT INTO grimoria.combat_character_participations
    (encounter_id, participant_id, character_id, name)
SELECT encounter.id, p.id, p."characterId", p.name
FROM grimoria.combat_encounters encounter
CROSS JOIN LATERAL jsonb_to_recordset(encounter.state->'participants')
    AS p(id uuid, "characterId" uuid, name text)
WHERE encounter.ended_at IS NULL AND p."characterId" IS NOT NULL;
