WITH requested AS MATERIALIZED (
    SELECT * FROM jsonb_to_recordset($5::jsonb) AS q(
        "packId" text, "packVersion" text, "entryId" text, "revision" integer)
)
SELECT e.pack_id,e.version,e.entry_id,e.revision
FROM grimoria.catalog_visible_entries($1,$2,$3) e
JOIN requested q ON (e.pack_id,e.version,e.entry_id,e.revision)=(q."packId",q."packVersion",q."entryId",q.revision)
-- A sheet interprets its already pinned reference against the exact release it
-- acquired. A different active release with identical public keys cannot grant access.
WHERE NOT EXISTS (
    SELECT FROM grimoria.catalog_references p
    JOIN grimoria.catalog_releases pinned ON pinned.id=p.release_id
    WHERE p.campaign_id=$1 AND p.character_id=$4 AND p.release_id<>e.release_id
      AND (pinned.pack_id,pinned.version,p.entry_id,p.revision)=(e.pack_id,e.version,e.entry_id,e.revision)
)
