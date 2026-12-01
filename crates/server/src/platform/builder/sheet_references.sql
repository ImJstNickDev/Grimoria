SELECT e.pack_id, e.version AS pack_version, e.entry_id, e.release_id, e.revision,
       t.summary->>'name' AS name, e.source_name, e.kind
FROM grimoria.catalog_references p
JOIN grimoria.catalog_entry_details e
  ON (e.release_id,e.entry_id,e.revision)=(p.release_id,p.entry_id,p.revision)
JOIN grimoria.catalog_releases r ON r.id=e.release_id
CROSS JOIN LATERAL grimoria.catalog_localized_entry(e.release_id,e.entry_id,
    COALESCE((SELECT language FROM grimoria.catalog_language_preferences WHERE account_id=$2),'it')) t
WHERE p.campaign_id=$1 AND p.character_id=$4 AND ($3 OR p.account_id=$2)
  AND (r.campaign_id IS NULL OR r.campaign_id=$1)
  AND grimoria.catalog_entry_visible($1,$2,$3,e.release_id,e.entry_id,e.visibility)
  AND NOT EXISTS (
      SELECT FROM grimoria.campaign_catalog_entries current
      WHERE current.campaign_id=$1 AND current.entry_id=e.entry_id
        AND NOT grimoria.catalog_entry_visible($1,$2,$3,current.release_id,current.entry_id,current.visibility)
  )
ORDER BY e.pack_id,e.entry_id,e.revision,e.version
