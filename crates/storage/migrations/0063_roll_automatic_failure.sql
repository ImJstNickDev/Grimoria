-- An ordinary physical request can end in a rules-driven failure
-- without a fabricated die result. Old requests retain their original semantics.
ALTER TABLE grimoria.narrative_roll_targets
ADD COLUMN automatic_failure boolean NOT NULL DEFAULT false;
