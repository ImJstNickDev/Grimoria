CREATE TABLE grimoria.narrative_playbacks (
    id uuid PRIMARY KEY,
    campaign_id uuid NOT NULL,
    publication_id uuid NOT NULL,
    revision bigint NOT NULL CHECK (revision > 0),
    program_revision bigint NOT NULL CHECK (program_revision > 0),
    status text NOT NULL CHECK (status IN ('preparing','playing','paused','ended')),
    position_ms bigint NOT NULL CHECK (position_ms >= 0),
    anchor_server_ms bigint,
    duration_ms bigint NOT NULL CHECK (duration_ms > 0 AND position_ms <= duration_ms),
    hold boolean NOT NULL,
    UNIQUE (campaign_id, publication_id, id),
    FOREIGN KEY (campaign_id, publication_id)
        REFERENCES grimoria.narrative_publications (campaign_id, id) ON DELETE CASCADE,
    CHECK ((status = 'playing') = (anchor_server_ms IS NOT NULL))
);

CREATE INDEX narrative_playback_due_idx
    ON grimoria.narrative_playbacks ((anchor_server_ms + duration_ms - position_ms))
    WHERE status = 'playing';

ALTER TABLE grimoria.narrative_targets ADD COLUMN playback_id uuid,
    ADD FOREIGN KEY (campaign_id,publication_id,playback_id)
        REFERENCES grimoria.narrative_playbacks (campaign_id,publication_id,id);
CREATE INDEX narrative_playback_targets_idx ON grimoria.narrative_targets (playback_id)
    WHERE is_current;

CREATE OR REPLACE VIEW grimoria.narrative_visible_targets AS
SELECT t.*
FROM grimoria.narrative_targets t
JOIN grimoria.memberships m
    ON (m.campaign_id, m.account_id, m.joined_at) = (t.campaign_id, t.account_id, t.joined_at)
    AND m.role = 'player' AND m.revoked_at IS NULL
JOIN grimoria.accounts a ON a.id = m.account_id AND NOT a.suspended
WHERE t.hidden_at IS NULL AND t.revoked_at IS NULL
  AND (t.character_id IS NULL OR EXISTS (
      SELECT 1 FROM grimoria.characters c
      WHERE (c.campaign_id, c.id, c.account_id) = (t.campaign_id, t.character_id, t.account_id)
          AND c.status = 'active'
  ));

-- Reports expire. They are never appended to the campaign event stream.
CREATE UNLOGGED TABLE grimoria.narrative_playback_devices (
    playback_id uuid NOT NULL REFERENCES grimoria.narrative_playbacks(id) ON DELETE CASCADE,
    account_id uuid NOT NULL REFERENCES grimoria.accounts(id) ON DELETE CASCADE,
    device_id uuid NOT NULL,
    revision bigint NOT NULL,
    serial bigint NOT NULL,
    status text NOT NULL,
    position_ms bigint,
    updated_server_ms bigint NOT NULL,
    PRIMARY KEY (playback_id, account_id, device_id)
);
CREATE INDEX narrative_devices_expire_idx ON grimoria.narrative_playback_devices (updated_server_ms);

ALTER TABLE grimoria.notifications DROP CONSTRAINT notifications_mode_check,
    ADD CHECK (mode IN ('silent','normal','important','interactive','forced_dialog','forced_live','cinematic')),
    ADD CHECK (mode <> 'cinematic' OR
        (target_kind IS NOT DISTINCT FROM 'publication' AND NOT dismissible AND NOT may_defer));

-- Natural completion is a server event, with no acting Dungeon Master.
ALTER TABLE grimoria.game_events ALTER COLUMN actor_id DROP NOT NULL;
