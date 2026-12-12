CREATE TABLE grimoria.campaign_created_objects (
    id uuid PRIMARY KEY,
    campaign_id uuid NOT NULL REFERENCES grimoria.campaigns ON DELETE CASCADE,
    cast_id uuid NOT NULL UNIQUE,
    encounter_id uuid REFERENCES grimoria.combat_encounters ON DELETE SET NULL,
    revision integer NOT NULL DEFAULT 1 CHECK (revision > 0),
    record jsonb NOT NULL,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    CHECK (jsonb_typeof(record) = 'object'
        AND record ?& ARRAY['id','castId','source','origin','name','position','materials','durationMinutes','elapsedMinutes','ended','contacts']
        AND (record->>'id')::uuid = id
        AND (record->>'castId')::uuid = cast_id
        AND jsonb_typeof(record->'contacts') = 'object'
        AND (record->>'durationMinutes')::bigint > 0
        AND (record->>'elapsedMinutes')::bigint >= 0)
);

CREATE INDEX campaign_created_objects_encounter
    ON grimoria.campaign_created_objects(campaign_id, encounter_id);

-- A cast session or character can be removed after the physical manifestation
-- has already been created. The cast id remains its durable lookup key.
-- Leave concluded snapshots as they stood at closure. Live objects move to the
-- campaign table, including the objects still active at the end of old encounters.
INSERT INTO grimoria.campaign_created_objects(id,campaign_id,cast_id,encounter_id,record)
SELECT (o.record->>'id')::uuid,e.campaign_id,(o.record->>'castId')::uuid,
       CASE WHEN e.ended_at IS NULL THEN e.id ELSE NULL END,
       jsonb_set(o.record, '{contacts}', COALESCE((
           SELECT jsonb_object_agg(c.key,c.value)
           FROM jsonb_each(o.record->'contacts') c
           JOIN grimoria.active_suppression_sources s
             ON s.campaign_id=e.campaign_id AND s.id=c.key::uuid
       ), '{}'::jsonb))
FROM grimoria.combat_encounters e
CROSS JOIN LATERAL jsonb_array_elements(COALESCE(e.state->'createdObjects','[]'::jsonb)) o(record);

UPDATE grimoria.combat_encounters SET state=state-'createdObjects'
WHERE ended_at IS NULL AND state ? 'createdObjects';
