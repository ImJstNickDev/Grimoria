-- Legacy asset bytes remain in PostgreSQL. The UUID of a confirmed video
-- names its immutable file in the server-managed media directory.
DROP VIEW grimoria.readable_assets;
ALTER TABLE grimoria.assets
    DROP COLUMN size_bytes,
    DROP CONSTRAINT assets_media_type_check,
    ALTER COLUMN content DROP NOT NULL,
    ADD COLUMN video_size_bytes integer,
    ADD COLUMN duration_ms bigint,
    ADD COLUMN size_bytes integer GENERATED ALWAYS AS (
        coalesce(video_size_bytes, octet_length(content))
    ) STORED NOT NULL,
    ADD CONSTRAINT assets_storage_check CHECK (
        (
            media_type IN ('video/mp4', 'video/webm') AND content IS NULL
            AND video_size_bytes IS NOT NULL AND video_size_bytes > 0
            AND duration_ms IS NOT NULL AND duration_ms BETWEEN 1 AND 1800000
            AND audience = 'private'
        ) OR (
            media_type IN ('image/png', 'image/jpeg', 'image/webp', 'application/pdf', 'text/plain')
            AND content IS NOT NULL AND size_bytes BETWEEN 1 AND 5242880
            AND video_size_bytes IS NULL AND duration_ms IS NULL
        )
    );

CREATE INDEX assets_video_size_idx ON grimoria.assets (id)
    INCLUDE (size_bytes) WHERE duration_ms IS NOT NULL;

CREATE OR REPLACE VIEW grimoria.readable_assets AS
SELECT asset.id, asset.campaign_id, member.account_id, asset.name, asset.media_type,
       asset.size_bytes, asset.content, asset.created_at,
       CASE WHEN member.role = 'dm' AND staged.asset_id IS NULL THEN asset.audience END AS audience,
       CASE WHEN member.role = 'dm' AND staged.asset_id IS NULL THEN asset.character_id END AS character_id,
       asset.duration_ms
FROM grimoria.assets asset
JOIN grimoria.memberships member ON member.campaign_id = asset.campaign_id AND member.revoked_at IS NULL
JOIN grimoria.accounts account ON account.id = member.account_id AND NOT account.suspended
LEFT JOIN grimoria.narrative_chat_uploads staged ON staged.asset_id = asset.id
WHERE (staged.asset_id IS NULL AND (member.role = 'dm' OR asset.audience = 'campaign' OR (
    asset.audience = 'character' AND EXISTS (
        SELECT 1 FROM grimoria.characters character
        WHERE character.campaign_id = asset.campaign_id
          AND character.id = asset.character_id
          AND character.account_id = member.account_id
          AND character.status = 'active'
    )
))) OR (
    NOT EXISTS (SELECT FROM grimoria.instance_modules i WHERE i.module_id = 'rtdungeon' AND NOT i.enabled)
    AND NOT EXISTS (
        SELECT FROM grimoria.campaign_modules m
        WHERE m.campaign_id = asset.campaign_id AND m.module_id = 'rtdungeon' AND NOT m.enabled
    )
    AND (
        EXISTS (
            SELECT FROM grimoria.narrative_asset_grants n
            WHERE (n.campaign_id, n.account_id, n.asset_id) = (asset.campaign_id, member.account_id, asset.id)
        )
        OR EXISTS (
            SELECT FROM grimoria.chat_asset_grants ch
            WHERE (ch.campaign_id, ch.account_id, ch.asset_id) = (asset.campaign_id, member.account_id, asset.id)
        )
    )
);
