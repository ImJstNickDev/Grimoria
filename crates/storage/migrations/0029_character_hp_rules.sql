-- Missing configuration uses automatic resolution for qualified HP rules.
-- Keep DM-only defense declarations outside the historical sheet projection.
CREATE TABLE grimoria.character_hp_rules (
    character_id uuid PRIMARY KEY,
    campaign_id uuid NOT NULL,
    configuration jsonb NOT NULL CHECK (jsonb_typeof(configuration) = 'object'),
    FOREIGN KEY (campaign_id, character_id)
        REFERENCES grimoria.character_sheets(campaign_id, character_id) ON DELETE CASCADE
);
