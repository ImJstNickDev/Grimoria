WITH sources AS (
    SELECT e.*
    FROM (SELECT DISTINCT * FROM unnest($1::uuid[],$2::text[]) p(release_id,entry_id)) p
    JOIN grimoria.catalog_entry_details e USING(release_id,entry_id)
), fixed AS (
    SELECT e.release_id,e.entry_id,r.target_release_id,r.target_entry_id,
        e.entry->'data'->parts[1]->(parts[2]::integer) AS definition,
        '/'||parts[1]||'/'||parts[2] AS path,NULL::text AS target_group
    FROM sources e JOIN grimoria.catalog_relations r USING(release_id,entry_id)
    CROSS JOIN LATERAL regexp_matches(r.kind,'^/(itemCasting|spellGrants)/([0-9]+)/target$') parts
), selected AS (
    SELECT e.release_id,e.entry_id,sp.release_id AS target_release_id,sp.entry_id AS target_entry_id,
        g.definition,'/spellGrants/'||(g.position-1)::text AS path,c.group_key AS target_group
    FROM jsonb_to_recordset($6::jsonb) c(release_id uuid,entry_id text,group_key text,local_id text,pack_id text,version text,target text,revision integer)
    JOIN sources e USING (release_id,entry_id)
    CROSS JOIN LATERAL jsonb_array_elements(e.entry #> '{data,spellGrants}') WITH ORDINALITY AS g(definition,position)
    JOIN grimoria.catalog_entry_details sp ON (sp.pack_id,sp.version,sp.entry_id,sp.revision)=(c.pack_id,c.version,c.target,c.revision)
    WHERE g.definition->>'targetChoice'=c.local_id AND sp.kind='spell'
), edges AS (
    SELECT * FROM fixed UNION ALL SELECT * FROM selected
)
SELECT e.release_id,e.entry_id,e.target_release_id,e.target_entry_id,e.definition,e.target_group,
    sp.pack_id,sp.version,sp.revision,(sp.entry #>> '{data,level}')::integer AS base_level,
    COALESCE(sp.entry #> '{data,ritual}' = 'true'::jsonb,false) AS ritual,
    local.summary->>'name' AS spell_name,cost.target_release_id AS cost_release,cost.target_entry_id AS cost_entry,
    scope.target_release_id AS class_release,scope.target_entry_id AS class_entry
FROM edges e
JOIN grimoria.catalog_entry_details sp ON (sp.release_id,sp.entry_id)=(e.target_release_id,e.target_entry_id)
CROSS JOIN LATERAL grimoria.catalog_localized_entry(sp.release_id,sp.entry_id,
    COALESCE((SELECT language FROM grimoria.catalog_language_preferences WHERE account_id=$4),'it')) local
LEFT JOIN grimoria.catalog_relations cost ON (cost.release_id,cost.entry_id)=(e.release_id,e.entry_id)
    AND cost.kind=e.path||'/resource/target'
LEFT JOIN grimoria.catalog_relations scope ON (scope.release_id,scope.entry_id)=(e.release_id,e.entry_id)
    AND scope.kind=e.path||'/class/target'
WHERE grimoria.catalog_entry_visible($3,$4,$5,sp.release_id,sp.entry_id,sp.visibility)
AND (e.definition->>'ritualOnly' IS DISTINCT FROM 'true' OR sp.entry #> '{data,ritual}' = 'true'::jsonb)
AND NOT EXISTS (SELECT FROM grimoria.campaign_catalog_entries current WHERE current.campaign_id=$3 AND current.entry_id=sp.entry_id
    AND NOT grimoria.catalog_entry_visible($3,$4,$5,current.release_id,current.entry_id,current.visibility))
ORDER BY e.release_id,e.entry_id,e.path,e.target_group,e.target_entry_id
