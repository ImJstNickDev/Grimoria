ALTER TABLE grimoria.character_concentrations ADD COLUMN duration jsonb;
CREATE INDEX concentration_turn_durations ON grimoria.character_concentrations(campaign_id,(duration->>'encounterId'))
    WHERE ended_at IS NULL AND duration IS NOT NULL;
