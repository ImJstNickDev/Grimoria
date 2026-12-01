-- Lifecycle commands serialize on the character and its sheet. An absent row
-- represents a living character with no advancement unlocked.
CREATE TABLE grimoria.character_sheet_lifecycle (
    character_id uuid PRIMARY KEY REFERENCES grimoria.character_sheets(character_id) ON DELETE CASCADE,
    death_state text NOT NULL DEFAULT 'alive' CHECK (death_state IN ('alive', 'pending', 'finalized')),
    advancement_id uuid UNIQUE,
    advancement_from_level smallint CHECK (advancement_from_level BETWEEN 1 AND 19),
    CHECK ((advancement_id IS NULL) = (advancement_from_level IS NULL)),
    CHECK (death_state <> 'finalized' OR advancement_id IS NULL)
);
