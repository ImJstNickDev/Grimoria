ALTER TABLE grimoria.narrative_roll_targets
    ADD COLUMN d20_substitution smallint CHECK (d20_substitution BETWEEN 1 AND 20);
