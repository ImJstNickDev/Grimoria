ALTER TABLE grimoria.magic_casts
    ADD COLUMN spell_release_id uuid REFERENCES grimoria.catalog_releases(id);

CREATE TABLE grimoria.magic_cast_effects (
    cast_id uuid NOT NULL REFERENCES grimoria.magic_casts(id) ON DELETE CASCADE,
    character_id uuid NOT NULL REFERENCES grimoria.characters(id) ON DELETE CASCADE,
    effect_id uuid NOT NULL UNIQUE,
    PRIMARY KEY (cast_id, character_id)
);
