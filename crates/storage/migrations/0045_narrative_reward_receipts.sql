-- Only the Dungeon Master projection reads the result of a material game action.
ALTER TABLE grimoria.narrative_run_effects ADD COLUMN staff_detail jsonb;
