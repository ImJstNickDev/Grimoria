-- Missing settings use the server's baseline. Null character permissions inherit
-- their campaign value. Sparse details are validated by the typed action and
-- profile field sets in the game policy.
CREATE TABLE grimoria.game_campaign_policies (
    campaign_id uuid PRIMARY KEY REFERENCES grimoria.campaigns (id) ON DELETE CASCADE,
    revision integer NOT NULL CHECK (revision > 0),
    outside_session boolean NOT NULL,
    current_hp boolean NOT NULL,
    profile boolean NOT NULL,
    details jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(details) = 'object')
);

CREATE TABLE grimoria.game_character_policies (
    campaign_id uuid NOT NULL,
    character_id uuid NOT NULL,
    revision integer NOT NULL CHECK (revision > 0),
    current_hp boolean,
    profile boolean,
    details jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(details) = 'object'),
    PRIMARY KEY (campaign_id, character_id),
    FOREIGN KEY (campaign_id, character_id)
        REFERENCES grimoria.character_sheets (campaign_id, character_id) ON DELETE CASCADE
);
