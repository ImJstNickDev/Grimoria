-- Input contains only sheet references visible to this reader, pinned to their release.
WITH pins AS (
    SELECT * FROM unnest($4::uuid[], $5::text[]) AS p(release_id, entry_id)
)
, inventory_pins AS (
    SELECT * FROM unnest($6::uuid[], $7::text[]) AS p(release_id, entry_id)
)
SELECT e.release_id, r.pack_id, r.version AS pack_version, e.revision, e.entry_id, e.entry->'data' AS data,
    COALESCE((
        SELECT jsonb_object_agg(d.entry_id, tr.summary->>'name')
        FROM grimoria.catalog_relations rel
        JOIN grimoria.catalog_entries d ON (d.release_id,d.entry_id)=(rel.target_release_id,rel.target_entry_id)
        CROSS JOIN LATERAL grimoria.catalog_localized_entry(d.release_id,d.entry_id,
            COALESCE((SELECT language FROM grimoria.catalog_language_preferences WHERE account_id=$2),'it')) tr
        WHERE (rel.release_id,rel.entry_id)=(e.release_id,e.entry_id) AND d.kind='damage-type'
          AND grimoria.catalog_entry_visible($1,$2,$3,d.release_id,d.entry_id,d.visibility)
          AND (EXISTS (SELECT FROM inventory_pins owned WHERE (owned.release_id,owned.entry_id)=(e.release_id,e.entry_id))
               OR EXISTS (SELECT FROM pins dep WHERE (dep.release_id,dep.entry_id)=(d.release_id,d.entry_id))
               OR EXISTS (SELECT FROM grimoria.campaign_catalog_entries cur
                   WHERE (cur.campaign_id,cur.release_id,cur.entry_id)=($1,d.release_id,d.entry_id)))
          AND NOT EXISTS (SELECT FROM grimoria.campaign_catalog_entries cur
               WHERE cur.campaign_id=$1 AND cur.entry_id=d.entry_id
                 AND NOT grimoria.catalog_entry_visible($1,$2,$3,cur.release_id,cur.entry_id,cur.visibility))
    ), '{}'::jsonb) AS damage_names
FROM pins JOIN grimoria.catalog_entries e USING(release_id,entry_id)
JOIN grimoria.catalog_releases r ON r.id=e.release_id
WHERE e.kind IN ('weapon','spell','action','proficiency')
   OR (e.kind IN ('equipment','magic-item') AND EXISTS (
       SELECT FROM inventory_pins owned WHERE (owned.release_id,owned.entry_id)=(e.release_id,e.entry_id)))
