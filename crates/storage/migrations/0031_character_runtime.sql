CREATE TABLE grimoria.character_runtime_state (
    campaign_id uuid NOT NULL,
    character_id uuid PRIMARY KEY,
    state jsonb NOT NULL CHECK (jsonb_typeof(state) = 'object'),
    FOREIGN KEY (campaign_id, character_id)
        REFERENCES grimoria.character_sheets (campaign_id, character_id) ON DELETE CASCADE
);
