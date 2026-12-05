ALTER TABLE grimoria.magic_casts DROP CONSTRAINT magic_casts_status_check;
ALTER TABLE grimoria.magic_casts ADD CHECK (status IN
    ('prepared','casting','announced','confirmed','cancelled','resolved','interrupted','delayed'));
CREATE INDEX magic_pending_focus ON grimoria.magic_casts(campaign_id, character_id,(preview->>'concentrationAfter'))
    WHERE status IN ('casting','delayed');
