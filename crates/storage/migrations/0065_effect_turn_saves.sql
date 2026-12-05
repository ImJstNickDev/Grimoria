CREATE TABLE grimoria.effect_turn_saves (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    encounter_id uuid NOT NULL REFERENCES grimoria.combat_encounters ON DELETE CASCADE,
    participant_id uuid NOT NULL,
    character_id uuid REFERENCES grimoria.characters ON DELETE CASCADE,
    effect_id uuid NOT NULL,
    visit int NOT NULL,
    link jsonb NOT NULL,
    status text NOT NULL DEFAULT 'open' CHECK (status IN ('open','requested','resolved','obsolete')),
    dc int,
    total int,
    UNIQUE (encounter_id,participant_id,effect_id,visit)
);

CREATE INDEX effect_turn_saves_open
    ON grimoria.effect_turn_saves(encounter_id,participant_id,effect_id)
    WHERE status IN ('open','requested');

CREATE OR REPLACE FUNCTION grimoria.effect_save_active(campaign uuid, target uuid, session uuid, link jsonb)
RETURNS boolean LANGUAGE sql STABLE STRICT AS $$
    SELECT EXISTS (
        SELECT FROM grimoria.character_sheets sheet
        JOIN grimoria.game_sessions game ON game.campaign_id=sheet.campaign_id
        WHERE (sheet.campaign_id,sheet.character_id,game.id)=($1,$2,$3)
          AND game.ended_at IS NULL
          AND sheet.state->'effects' @> jsonb_build_array(jsonb_strip_nulls(jsonb_build_object(
              'id',$4->'effectId','reference',$4->'reference','sourceReleaseId',$4->'release')))
          AND CASE WHEN $4->>'window' IS NULL THEN NOT EXISTS (
              SELECT FROM grimoria.combat_encounters e
              WHERE (e.campaign_id,e.session_id)=($1,$3) AND e.ended_at IS NULL
                AND e.state->'participants' @> jsonb_build_array(jsonb_build_object('characterId',$2))
          ) ELSE EXISTS (
              SELECT FROM grimoria.effect_turn_saves w
              JOIN grimoria.combat_encounters e ON e.id=w.encounter_id
              WHERE w.id=($4->>'window')::uuid AND w.status='requested'
                AND w.character_id=$2 AND (e.campaign_id,e.session_id)=($1,$3)
                AND e.ended_at IS NULL AND e.state->'participants' @>
                    jsonb_build_array(jsonb_build_object('id',w.participant_id))
          ) END
    );
$$;
