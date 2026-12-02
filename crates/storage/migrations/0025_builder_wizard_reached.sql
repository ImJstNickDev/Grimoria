ALTER TABLE grimoria.builder_drafts
    ADD COLUMN wizard_reached jsonb,
    ADD CONSTRAINT builder_drafts_wizard_reached_check CHECK (
        wizard_reached IS NULL OR (mode = 'guided' AND jsonb_typeof(wizard_reached) = 'array'
            AND wizard_reached <@ '["species", "lineage", "level", "class", "subclass", "background",
                "abilities", "features", "proficiencies", "options", "hp", "spells", "equipment", "profile"]'::jsonb)
    );
