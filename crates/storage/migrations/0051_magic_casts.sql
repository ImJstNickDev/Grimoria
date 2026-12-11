CREATE TABLE grimoria.magic_casts (
    id uuid PRIMARY KEY,
    campaign_id uuid NOT NULL,
    character_id uuid NOT NULL,
    membership_epoch uuid NOT NULL,
    session_id uuid,
    status text NOT NULL CHECK (status IN ('prepared','confirmed','cancelled','resolved','interrupted')),
    revision integer NOT NULL DEFAULT 1 CHECK (revision > 0),
    selection jsonb NOT NULL,
    preview jsonb NOT NULL,
    result jsonb,
    encounter_id uuid,
    turn_number integer,
    turn_cast jsonb,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    updated_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    FOREIGN KEY (campaign_id, character_id)
        REFERENCES grimoria.character_sheets(campaign_id, character_id) ON DELETE CASCADE,
    FOREIGN KEY (campaign_id, session_id) REFERENCES grimoria.game_sessions(campaign_id,id)
);
CREATE INDEX magic_cast_character ON grimoria.magic_casts(campaign_id, character_id, updated_at DESC);
CREATE INDEX magic_cast_session ON grimoria.magic_casts(campaign_id, session_id, updated_at DESC)
    WHERE status IN ('confirmed','resolved','interrupted');
CREATE INDEX magic_cast_turn ON grimoria.magic_casts(encounter_id, turn_number, character_id)
    WHERE turn_cast IS NOT NULL;
