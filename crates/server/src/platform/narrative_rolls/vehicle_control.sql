WITH visible AS NOT MATERIALIZED (
    SELECT release_id,entry_id,pack_id,version,revision,kind,entry,source_name
    FROM grimoria.catalog_visible_entries($1,$2,true)
), profiles AS (
    SELECT source_entry.release_id,source_entry.entry_id,source_entry.revision,source_entry.source_name,
        terrain.key,prof.pack_id,prof.version,prof.entry_id AS proficiency_id,prof.revision AS proficiency_revision
    FROM visible source_entry
    CROSS JOIN (VALUES ('land'::text), ('water')) AS terrain(key)
    JOIN grimoria.catalog_relations link ON (link.release_id,link.entry_id)=(source_entry.release_id,source_entry.entry_id)
        AND link.kind=('/vehicleControl/' || terrain.key || '/target')
    JOIN visible prof ON (prof.release_id,prof.entry_id)=(link.target_release_id,link.target_entry_id)
    WHERE ($3::uuid IS NULL OR (source_entry.release_id,source_entry.entry_id,source_entry.revision)=($3,$4::text,$5::integer))
        AND ($6::text IS NULL OR terrain.key=$6)
        AND source_entry.kind='rule'
        AND source_entry.entry#>'{data,vehicleControl,version}'='1'::jsonb
        AND source_entry.entry->>'availability' IS DISTINCT FROM 'operational'
        AND prof.entry_id=source_entry.entry#>>ARRAY['data','vehicleControl',terrain.key,'target']
        AND prof.kind='proficiency' AND prof.entry#>>'{data,category}'='vehicle'
        AND prof.entry->>'availability' IS DISTINCT FROM 'operational'
)
