ALTER TABLE grimoria.narrative_roll_targets
    ADD COLUMN effect_save jsonb,
    ADD COLUMN effect_save_success boolean,
    ADD CONSTRAINT narrative_roll_target_effect_save_outcome
        CHECK (effect_save_success IS NULL OR effect_save IS NOT NULL);

CREATE FUNCTION grimoria.effect_save_active(campaign uuid, target uuid, session uuid, link jsonb)
RETURNS boolean LANGUAGE sql STABLE STRICT AS $$
    SELECT EXISTS (
        SELECT FROM grimoria.character_sheets sheet
        JOIN grimoria.game_sessions game ON game.campaign_id=sheet.campaign_id
        WHERE (sheet.campaign_id,sheet.character_id,game.id)=($1,$2,$3)
          AND game.ended_at IS NULL
          AND sheet.state->'effects' @> jsonb_build_array(jsonb_strip_nulls(jsonb_build_object(
              'id',$4->'effectId','reference',$4->'reference','sourceReleaseId',$4->'release')))
    );
$$;
