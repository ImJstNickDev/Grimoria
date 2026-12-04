ALTER TABLE grimoria.narrative_roll_targets
ADD COLUMN bonus_dice jsonb NOT NULL DEFAULT '[]'::jsonb CHECK (jsonb_typeof(bonus_dice)='array');
