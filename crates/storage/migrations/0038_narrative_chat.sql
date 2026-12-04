-- A player and all current Dungeon Masters share one conversation per enrollment.
-- Character-scoped lines are projected only during that character's active tenure.
CREATE TABLE grimoria.narrative_messages (
    id uuid PRIMARY KEY,campaign_id uuid NOT NULL REFERENCES grimoria.campaigns,
    player_id uuid NOT NULL, player_joined_at timestamptz NOT NULL, character_id uuid,
    session_id uuid,author_id uuid NOT NULL REFERENCES grimoria.accounts,
    author_name text NOT NULL,author_role text NOT NULL CHECK (author_role IN ('dm','player')),
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),edited_at timestamptz,revoked_at timestamptz,
    body text NOT NULL CHECK(char_length(body)<=8000),revision integer NOT NULL DEFAULT 1,
    pinned boolean NOT NULL DEFAULT false, quote_id uuid REFERENCES grimoria.narrative_messages,
    refs jsonb NOT NULL DEFAULT '[]' CHECK(jsonb_typeof(refs)='array'),
    UNIQUE(campaign_id,id),
    FOREIGN KEY(campaign_id,player_id) REFERENCES grimoria.memberships(campaign_id,account_id),
    FOREIGN KEY(campaign_id,session_id) REFERENCES grimoria.game_sessions(campaign_id,id),
    FOREIGN KEY(campaign_id,character_id) REFERENCES grimoria.characters(campaign_id,id)
);
CREATE INDEX narrative_chat_thread ON grimoria.narrative_messages(campaign_id,player_id,player_joined_at,created_at DESC,id DESC);
CREATE TABLE grimoria.narrative_chat_uploads (
    asset_id uuid PRIMARY KEY REFERENCES grimoria.assets ON DELETE CASCADE,
    campaign_id uuid NOT NULL,player_id uuid NOT NULL,player_joined_at timestamptz NOT NULL,
    uploader_epoch uuid NOT NULL,character_id uuid,
    FOREIGN KEY(campaign_id,player_id) REFERENCES grimoria.memberships(campaign_id,account_id),
    FOREIGN KEY(campaign_id,character_id) REFERENCES grimoria.characters(campaign_id,id)
);
CREATE TABLE grimoria.narrative_chat_attachments(
    message_id uuid NOT NULL REFERENCES grimoria.narrative_messages ON DELETE CASCADE,
    asset_id uuid NOT NULL REFERENCES grimoria.assets ON DELETE CASCADE,
    grant_access boolean NOT NULL,
    PRIMARY KEY (message_id,asset_id)
);
CREATE INDEX narrative_chat_attachment_asset ON grimoria.narrative_chat_attachments(asset_id);
-- Only a still-visible sent message releases a dedicated upload. A Dungeon
-- Master may read that message's original character context within the current
-- thread enrollment, while its player follows their active character.
CREATE VIEW grimoria.chat_asset_grants AS
SELECT DISTINCT msg.campaign_id, viewer.account_id, att.asset_id
FROM grimoria.narrative_chat_attachments att
JOIN grimoria.narrative_messages msg ON msg.id = att.message_id
JOIN grimoria.memberships player ON (player.campaign_id, player.account_id, player.joined_at)
    = (msg.campaign_id, msg.player_id, msg.player_joined_at)
    AND player.role = 'player' AND player.revoked_at IS NULL
JOIN grimoria.accounts sender_player ON sender_player.id = player.account_id AND NOT sender_player.suspended
JOIN grimoria.memberships viewer ON viewer.campaign_id = msg.campaign_id AND viewer.revoked_at IS NULL
WHERE att.grant_access AND msg.revoked_at IS NULL
  AND (viewer.role = 'dm' OR (
      viewer.account_id = msg.player_id AND (msg.character_id IS NULL OR EXISTS (
          SELECT FROM grimoria.characters c
          WHERE (c.campaign_id,c.id,c.account_id) = (msg.campaign_id,msg.character_id,msg.player_id)
            AND c.status = 'active'
      ))
  ));
CREATE TABLE grimoria.narrative_chat_reads(
    campaign_id uuid NOT NULL,player_id uuid NOT NULL,viewer_id uuid NOT NULL,viewer_joined_at timestamptz NOT NULL,
    message_id uuid NOT NULL REFERENCES grimoria.narrative_messages,
    PRIMARY KEY(campaign_id,player_id,viewer_id,viewer_joined_at,message_id)
);
CREATE INDEX narrative_chat_reads_message ON grimoria.narrative_chat_reads(message_id);
ALTER TABLE grimoria.campaign_settings ADD COLUMN narrative_between_sessions boolean NOT NULL DEFAULT true;
ALTER TABLE grimoria.notifications ADD COLUMN chat_message_id uuid REFERENCES grimoria.narrative_messages(id);

-- Both narrative surfaces reuse the campaign asset authorization boundary.
-- Existing direct grants continue to work if RTDungeon is disabled.
CREATE OR REPLACE VIEW grimoria.readable_assets AS
SELECT asset.id, asset.campaign_id, member.account_id, asset.name, asset.media_type,
       asset.size_bytes, asset.content, asset.created_at,
       CASE WHEN member.role = 'dm' AND staged.asset_id IS NULL THEN asset.audience END AS audience,
       CASE WHEN member.role = 'dm' AND staged.asset_id IS NULL THEN asset.character_id END AS character_id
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
