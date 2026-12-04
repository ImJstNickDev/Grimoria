-- Session-bound legacy messages retain their original revision FK. Narrative
-- deliveries can exist between sessions, and never enter the legacy inbox.
ALTER TABLE grimoria.notifications
    ADD COLUMN target_kind text CHECK (target_kind IN ('roll','publication','chat')),
    ADD COLUMN target_id uuid,
    ADD COLUMN character_id uuid,
    ADD COLUMN recipient_role text NOT NULL DEFAULT 'player' CHECK (recipient_role IN ('dm','player')),
    ADD COLUMN mode text NOT NULL DEFAULT 'normal' CHECK (mode IN ('silent','normal','important','interactive','forced_dialog','forced_live')),
    ADD COLUMN priority smallint NOT NULL DEFAULT 0 CHECK (priority BETWEEN 0 AND 100),
    ADD COLUMN dismissible boolean NOT NULL DEFAULT true,
    ADD COLUMN may_defer boolean NOT NULL DEFAULT false,
    ADD COLUMN delivered_at timestamptz,
    ADD COLUMN opened_at timestamptz,
    ADD COLUMN deferred_at timestamptz,
    ADD COLUMN deadline timestamptz,
    ADD COLUMN legacy_session_id uuid GENERATED ALWAYS AS
        (CASE WHEN target_kind IS NULL THEN session_id END) STORED,
    ALTER COLUMN session_id DROP NOT NULL,
    ADD CHECK ((target_kind IS NULL) = (target_id IS NULL)),
    ADD CHECK (target_kind IS NOT NULL OR session_id IS NOT NULL),
    ADD FOREIGN KEY (campaign_id,character_id) REFERENCES grimoria.characters(campaign_id,id);
DO $$
DECLARE old_key name;
BEGIN
  SELECT conname INTO STRICT old_key FROM pg_constraint
   WHERE conrelid='grimoria.notifications'::regclass
     AND confrelid='grimoria.notification_revisions'::regclass;
  EXECUTE format('ALTER TABLE grimoria.notifications DROP CONSTRAINT %I',old_key);
END $$;
ALTER TABLE grimoria.notifications
    ADD FOREIGN KEY (campaign_id,legacy_session_id,recipient_id,recipient_joined_at)
        REFERENCES grimoria.notification_revisions(campaign_id,session_id,recipient_id,recipient_joined_at),
    ADD FOREIGN KEY (campaign_id,session_id) REFERENCES grimoria.game_sessions(campaign_id,id),
    ADD FOREIGN KEY (campaign_id,recipient_id) REFERENCES grimoria.memberships(campaign_id,account_id);
CREATE INDEX narrative_inbox ON grimoria.notifications(campaign_id,recipient_id,priority DESC,created_at,id)
    WHERE target_kind IS NOT NULL AND dismissed_at IS NULL;
CREATE INDEX narrative_notice_target ON grimoria.notifications(campaign_id,recipient_id,target_kind,target_id)
    WHERE dismissed_at IS NULL AND target_kind IS NOT NULL;
