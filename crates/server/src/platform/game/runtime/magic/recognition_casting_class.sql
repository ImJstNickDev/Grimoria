-- A recorded class spell carries the exact selected spellcasting feature.
WITH source AS (
    SELECT e.release_id,e.entry_id,e.kind FROM grimoria.catalog_entry_details e
    JOIN grimoria.catalog_releases r ON r.id=e.release_id
    WHERE (e.pack_id,e.version,e.entry_id,e.revision)=($2,$3,$4,$5)
      AND (r.campaign_id IS NULL OR r.campaign_id=$1)
      AND e.entry #> '{data,spellcasting,castPolicy}' IS NOT NULL
), class AS (
    SELECT release_id,entry_id FROM source WHERE kind='class'
    UNION
    SELECT link.target_release_id,link.target_entry_id
    FROM source s JOIN grimoria.catalog_relations link USING(release_id,entry_id)
    WHERE s.kind='subclass' AND link.kind='/parent/target'
)
SELECT e.release_id,jsonb_build_object('entryId',e.entry_id,'packId',e.pack_id,
    'packVersion',e.version,'revision',e.revision) AS reference
FROM class c JOIN grimoria.catalog_entry_details e USING(release_id,entry_id)
JOIN grimoria.catalog_releases r ON r.id=e.release_id
WHERE e.kind='class' AND (r.campaign_id IS NULL OR r.campaign_id=$1)
