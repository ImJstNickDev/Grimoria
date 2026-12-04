ALTER TABLE grimoria.magic_casts DROP CONSTRAINT magic_casts_status_check;
ALTER TABLE grimoria.magic_casts ADD CHECK (status IN
    ('prepared','announced','confirmed','cancelled','resolved','interrupted'));
ALTER TABLE grimoria.magic_casts ADD COLUMN interrupted_by uuid;
ALTER TABLE grimoria.magic_casts ADD COLUMN announced_at timestamptz;
CREATE TABLE grimoria.spell_reactions (
    id uuid PRIMARY KEY,
    campaign_id uuid NOT NULL,
    session_id uuid NOT NULL,
    character_id uuid NOT NULL,
    owner_epoch uuid NOT NULL,
    initiator uuid NOT NULL,
    trigger text NOT NULL CHECK (trigger IN ('incomingAttack','magicMissile','observedCast')),
    origin_cast_id uuid REFERENCES grimoria.magic_casts(id),
    origin_revision integer,
    original_level smallint CHECK(original_level BETWEEN 0 AND 9),
    spell jsonb NOT NULL,
    sheet_revision integer NOT NULL,
    turn_context jsonb NOT NULL,
    expires_at timestamptz NOT NULL,
    status text NOT NULL DEFAULT 'pending' CHECK(status IN ('pending','declined','accepted','expired','withdrawn','resolved')),
    revision integer NOT NULL DEFAULT 1,
    result jsonb,
    FOREIGN KEY(campaign_id, character_id) REFERENCES grimoria.character_sheets(campaign_id,character_id) ON DELETE CASCADE,
    FOREIGN KEY(campaign_id,session_id) REFERENCES grimoria.game_sessions(campaign_id,id)
);
CREATE INDEX spell_reaction_player ON grimoria.spell_reactions(campaign_id,character_id,expires_at) WHERE status IN ('pending','accepted');
CREATE INDEX spell_reaction_origin ON grimoria.spell_reactions(origin_cast_id) WHERE status IN ('pending','accepted');
ALTER TABLE grimoria.notifications DROP CONSTRAINT notifications_target_kind_check;
ALTER TABLE grimoria.notifications ADD CONSTRAINT notifications_target_kind_check CHECK (
    target_kind IN ('roll','publication','chat','experience','inventoryOffer','magicCast','spellReaction','damageReaction')
);
