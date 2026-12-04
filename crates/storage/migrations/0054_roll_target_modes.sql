-- A physical request can have a different effective mode for each target.
ALTER TABLE grimoria.narrative_roll_targets
ADD COLUMN effective_mode text CHECK (effective_mode IN ('normal','advantage','disadvantage'));
