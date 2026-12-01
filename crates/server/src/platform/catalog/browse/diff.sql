WITH base AS (SELECT * FROM grimoria.catalog_selection_entries($2)),
candidate AS (SELECT * FROM grimoria.catalog_selection_entries($3)),
delta AS (
    SELECT coalesce(c.entry_id,b.entry_id) AS id,
        CASE WHEN b.entry_id IS NULL THEN 'added'
             WHEN c.entry_id IS NULL THEN 'removed' ELSE 'changed' END AS status
    FROM base b FULL JOIN candidate c USING(entry_id)
    WHERE (c.fingerprint,c.source_name) IS DISTINCT FROM (b.fingerprint,b.source_name)
)
SELECT jsonb_build_object(
    'baseReleaseIds', $2::uuid[],
    'added', ARRAY(SELECT id FROM delta WHERE status='added' ORDER BY id),
    'removed', ARRAY(SELECT id FROM delta WHERE status='removed' ORDER BY id),
    'changed', ARRAY(SELECT id FROM delta WHERE status='changed' ORDER BY id),
    'affected', ARRAY(
        SELECT jsonb_strip_nulls(jsonb_build_object(
            'consumer',f.consumer,'entryId',f.entry_id,'revision',f.revision,'releaseId',f.release_id,
            'characterId',ch.id,'characterName',ch.name))
        FROM grimoria.catalog_references f
        JOIN grimoria.catalog_entry_details pinned USING(release_id,entry_id)
        LEFT JOIN grimoria.characters ch ON ch.campaign_id=f.campaign_id AND ch.id=f.character_id
        LEFT JOIN grimoria.character_sheets sheet ON sheet.campaign_id=f.campaign_id AND sheet.character_id=f.character_id
        CROSS JOIN LATERAL (SELECT jsonb_build_object(
            'packId',pinned.pack_id,'packVersion',pinned.version,'entryId',f.entry_id,'revision',f.revision
        ) AS ref) exact
        JOIN delta d ON d.id=f.entry_id
        JOIN grimoria.catalog_releases r ON r.id=f.release_id
        LEFT JOIN candidate c ON c.entry_id=f.entry_id
        WHERE f.campaign_id=$1 AND (r.campaign_id IS NULL OR r.campaign_id=$1)
          AND (c.fingerprint,c.source_name) IS DISTINCT FROM (pinned.fingerprint,pinned.source_name)
          -- Older pins keep historical detail readable. Only report an affected
          -- sheet when it still uses the revision in its current build or state.
          AND (f.character_id IS NULL
            OR sheet.build->'species'=exact.ref OR sheet.build->'background'=exact.ref
            OR sheet.build->'classes' @> jsonb_build_array(exact.ref)
            OR sheet.build->'equipped' @> jsonb_build_array(exact.ref)
            OR sheet.evaluation->'references' @> jsonb_build_array(exact.ref)
            OR sheet.state->'references' @> jsonb_build_array(exact.ref)
            OR sheet.state->'items' @> jsonb_build_array(jsonb_build_object('reference',exact.ref))
            OR sheet.state->'effects' @> jsonb_build_array(jsonb_build_object('reference',exact.ref))
            OR sheet.state->'resources' @> jsonb_build_array(jsonb_build_object('reference',exact.ref)))
        ORDER BY f.consumer,f.entry_id,f.id
    )
)
