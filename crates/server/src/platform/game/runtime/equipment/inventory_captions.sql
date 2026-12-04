-- The request consists only of references already projected for the reader.
WITH requested AS MATERIALIZED (
    SELECT * FROM jsonb_to_recordset($3::jsonb) AS q("itemId" uuid, pin jsonb, "releaseId" uuid)
)
SELECT DISTINCT ON (q."itemId") q."itemId", e.source_name,
    localized.summary->>'name', localized.description
FROM requested q
JOIN grimoria.catalog_entry_details e
  ON (e.pack_id,e.version,e.entry_id,e.revision)=(
      q.pin->>'packId', q.pin->>'packVersion', q.pin->>'entryId', (q.pin->>'revision')::int
  )
JOIN grimoria.catalog_releases r ON r.id=e.release_id
CROSS JOIN LATERAL grimoria.catalog_localized_entry(e.release_id,e.entry_id,
    COALESCE((SELECT language FROM grimoria.catalog_language_preferences WHERE account_id=$2),'it')) localized
WHERE (r.campaign_id=$1 OR r.campaign_id IS NULL)
  AND (q."releaseId" IS NULL OR e.release_id=q."releaseId")
ORDER BY q."itemId",r.campaign_id NULLS LAST
