-- A legacy row is seeded at most once, even after its stock has left the sheet.
CREATE TABLE grimoria.inventory_seeded_items (
    character_id uuid NOT NULL REFERENCES grimoria.characters (id),
    legacy_id uuid NOT NULL,
    PRIMARY KEY (character_id, legacy_id)
);

CREATE TABLE grimoria.inventory_attunement_rests (
    rest_id uuid NOT NULL,
    character_id uuid NOT NULL,
    PRIMARY KEY (rest_id, character_id),
    FOREIGN KEY (rest_id, character_id) REFERENCES grimoria.character_rest_progress (rest_id, character_id)
);
