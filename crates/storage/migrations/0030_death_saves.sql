ALTER TABLE grimoria.character_sheet_lifecycle
    ADD COLUMN death_save_successes smallint NOT NULL DEFAULT 0
        CHECK (death_save_successes BETWEEN 0 AND 2),
    ADD COLUMN death_save_failures smallint NOT NULL DEFAULT 0
        CHECK (death_save_failures BETWEEN 0 AND 3),
    ADD COLUMN stable boolean NOT NULL DEFAULT false,
    ADD CHECK (NOT stable OR (death_save_successes = 0 AND death_save_failures = 0)),
    ADD CHECK (death_save_failures <> 3 OR death_state <> 'alive');
