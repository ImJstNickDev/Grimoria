CREATE TABLE grimoria.damage_reactions (
    id uuid PRIMARY KEY,
    campaign_id uuid NOT NULL,
    character_id uuid NOT NULL,
    owner_id uuid NOT NULL,
    owner_epoch uuid NOT NULL,
    session_id uuid NOT NULL,
    requested_by uuid NOT NULL,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    expires_at timestamptz NOT NULL,
    sheet_revision integer NOT NULL,
    revision integer NOT NULL DEFAULT 1,
    status text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','accepted','declined','cancelled','expired')),
    request jsonb NOT NULL,
    result jsonb,
    FOREIGN KEY (campaign_id,character_id,owner_id)
        REFERENCES grimoria.character_sheets(campaign_id,character_id,account_id) ON DELETE CASCADE,
    FOREIGN KEY (campaign_id,session_id)
        REFERENCES grimoria.game_sessions(campaign_id,id),
    FOREIGN KEY (campaign_id,requested_by)
        REFERENCES grimoria.memberships(campaign_id,account_id)
);
CREATE UNIQUE INDEX one_damage_reaction_per_target
    ON grimoria.damage_reactions(campaign_id,character_id) WHERE status='pending';
CREATE INDEX damage_reactions_feed
    ON grimoria.damage_reactions(campaign_id,character_id,created_at DESC);
