CREATE TABLE grimoria.assets (
    id uuid PRIMARY KEY,
    campaign_id uuid NOT NULL REFERENCES grimoria.campaigns(id) ON DELETE CASCADE,
    uploaded_by uuid NOT NULL REFERENCES grimoria.accounts(id),
    name text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 150),
    media_type text NOT NULL CHECK (
        media_type IN ('image/png', 'image/jpeg', 'image/webp', 'application/pdf', 'text/plain')
    ),
    content bytea NOT NULL,
    size_bytes integer GENERATED ALWAYS AS (octet_length(content)) STORED
        CHECK (size_bytes BETWEEN 1 AND 5242880),
    audience text NOT NULL CHECK (audience IN ('private', 'campaign', 'character')),
    character_id uuid,
    created_at timestamptz NOT NULL DEFAULT now(),
    CHECK ((audience = 'character') = (character_id IS NOT NULL)),
    FOREIGN KEY (campaign_id, character_id) REFERENCES grimoria.characters(campaign_id, id)
);

CREATE INDEX assets_campaign_created_idx
    ON grimoria.assets (campaign_id, created_at DESC, id);

CREATE VIEW grimoria.readable_assets AS
SELECT asset.id, asset.campaign_id, member.account_id, asset.name, asset.media_type,
       asset.size_bytes, asset.content, asset.created_at,
       CASE WHEN member.role = 'dm' THEN asset.audience END AS audience,
       CASE WHEN member.role = 'dm' THEN asset.character_id END AS character_id
FROM grimoria.assets asset
JOIN grimoria.memberships member ON member.campaign_id = asset.campaign_id AND member.revoked_at IS NULL
JOIN grimoria.accounts account ON account.id = member.account_id AND NOT account.suspended
WHERE member.role = 'dm' OR asset.audience = 'campaign' OR (
    asset.audience = 'character' AND EXISTS (
        SELECT 1 FROM grimoria.characters character
        WHERE character.campaign_id = asset.campaign_id
          AND character.id = asset.character_id
          AND character.account_id = member.account_id
          AND character.status = 'active'
    )
);
