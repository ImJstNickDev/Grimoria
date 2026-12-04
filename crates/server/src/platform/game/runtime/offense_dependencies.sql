-- Operational ownership permits the qualified links in the exact definition
-- even after the visible Compendium switches releases. Each target still
-- passes the live catalog authorization checks for the reader.
WITH owned AS (
    SELECT DISTINCT * FROM unnest($4::uuid[],$5::text[]) AS x(release_id,entry_id)
)
SELECT DISTINCT p.release_id AS source_release,p.entry_id AS source_entry,
    e.pack_id,e.version AS pack_version,e.entry_id,e.revision,
    tr.summary->>'name' AS name,tr.description
FROM owned p
JOIN grimoria.catalog_relations l ON (l.release_id,l.entry_id)=(p.release_id,p.entry_id)
JOIN grimoria.catalog_entry_details e ON (e.release_id,e.entry_id)=(l.target_release_id,l.target_entry_id)
JOIN grimoria.catalog_releases r ON r.id=e.release_id
CROSS JOIN LATERAL grimoria.catalog_localized_entry(e.release_id,e.entry_id,
    COALESCE((SELECT language FROM grimoria.catalog_language_preferences WHERE account_id=$2),'it')) tr
WHERE (r.campaign_id IS NULL OR r.campaign_id=$1)
  AND e.kind IN ('rule','feature','trait','action','option')
  AND grimoria.catalog_entry_visible($1,$2,$3,e.release_id,e.entry_id,e.visibility)
  AND NOT EXISTS (SELECT FROM grimoria.campaign_catalog_entries p
     WHERE p.campaign_id=$1 AND p.entry_id=e.entry_id
       AND NOT grimoria.catalog_entry_visible($1,$2,$3,p.release_id,p.entry_id,p.visibility))
ORDER BY source_release,source_entry,name
