WITH RECURSIVE visible_pins AS MATERIALIZED (
    SELECT e.release_id,e.entry_id,e.revision,e.operational,
           jsonb_build_object('packId',e.pack_id,'packVersion',e.version,'entryId',e.entry_id,'revision',e.revision) AS ref
    FROM grimoria.catalog_references p JOIN grimoria.catalog_entry_details e
      ON (e.release_id,e.entry_id,e.revision)=(p.release_id,p.entry_id,p.revision)
    JOIN grimoria.catalog_releases r ON r.id=e.release_id
    WHERE p.campaign_id=$1 AND p.character_id=$4 AND ($3 OR p.account_id=$2)
      AND (r.campaign_id IS NULL OR r.campaign_id=$1)
      AND grimoria.catalog_entry_visible($1,$2,$3,e.release_id,e.entry_id,e.visibility)
      AND (NOT e.operational
           OR grimoria.catalog_dependency_visible($1,$2,$3,e.release_id,e.entry_id,e.visibility,true))
      AND NOT EXISTS (
          SELECT FROM grimoria.campaign_catalog_entries current
          WHERE current.campaign_id=$1 AND current.entry_id=e.entry_id
            AND NOT grimoria.catalog_entry_visible($1,$2,$3,current.release_id,current.entry_id,current.visibility)
      )
), sheet AS MATERIALIZED (
    SELECT evaluation FROM grimoria.character_sheets WHERE campaign_id=$1 AND character_id=$4
      AND ($3 OR account_id=$2) AND EXISTS (SELECT FROM visible_pins v WHERE v.operational)
), actual_grants AS MATERIALIZED (
    SELECT g->'source' AS owner,g->'benefit'->'entry' AS target
    FROM sheet s CROSS JOIN LATERAL jsonb_array_elements(coalesce(s.evaluation->'grants','[]')) g
    UNION
    SELECT origin->'source',g->'benefit'->'entry'
    FROM sheet s CROSS JOIN LATERAL jsonb_array_elements(coalesce(s.evaluation->'grants','[]')) g
    CROSS JOIN LATERAL jsonb_array_elements(coalesce(g->'alsoGrantedBy','[]')) origin
    UNION
    SELECT spell->'source',spell->'entry'
    FROM sheet s CROSS JOIN LATERAL jsonb_array_elements(coalesce(s.evaluation->'alwaysPreparedSpells','[]')) spell
), actual_edges AS MATERIALIZED (
    SELECT owner.release_id,owner.entry_id,destination.release_id AS target_release_id,destination.entry_id AS target_entry_id
    FROM actual_grants g JOIN visible_pins owner ON owner.ref=g.owner
    JOIN visible_pins destination ON destination.ref=g.target AND destination.operational
    JOIN grimoria.catalog_relations r ON (r.release_id,r.entry_id)=(owner.release_id,owner.entry_id)
    WHERE (r.target_release_id,r.target_entry_id)=(destination.release_id,destination.entry_id)
      AND (r.kind='grants' OR r.kind ~ '/grants/[0-9]+/entry/target$')
), disclosed(release_id,entry_id) AS (
    SELECT v.release_id,v.entry_id FROM visible_pins v WHERE NOT v.operational
    UNION
    SELECT edge.target_release_id,edge.target_entry_id
    FROM disclosed d JOIN actual_edges edge USING(release_id,entry_id)
)
SELECT e.pack_id, e.version AS pack_version, e.entry_id, e.release_id, e.revision,
       t.summary->>'name' AS name, e.source_name, e.kind,
       CASE WHEN e.kind='proficiency' THEN e.entry #>> '{data,category}' END AS proficiency_category,
       CASE WHEN e.kind='equipment' THEN e.entry->'data' END AS equipment_data,
       CASE WHEN e.kind='spell' AND jsonb_typeof(e.entry #> '{data,level}')='number'
            THEN (e.entry #>> '{data,level}')::numeric::int END AS spell_level,
       CASE WHEN e.kind IN ('class','subclass') THEN e.entry #>> '{data,spellcasting,ability}' END AS casting_ability,
       (e.kind IN ('class','subclass') AND (e.entry #> '{data,spellcasting,pact}') IS NOT NULL) AS casting_pact,
       CASE WHEN e.kind IN ('species','lineage') THEN e.entry #> '{data,movement}' END AS species_movement,
       CASE WHEN e.kind IN ('species','lineage') AND jsonb_typeof(e.entry #> '{data,size}')='array'
            THEN ARRAY(SELECT jsonb_array_elements_text(e.entry #> '{data,size}')) END AS species_sizes,
       CASE WHEN e.kind='class' AND jsonb_typeof(e.entry #> '{data,savingThrows}')='array'
            THEN ARRAY(SELECT jsonb_array_elements_text(e.entry #> '{data,savingThrows}')) END AS class_saves,
       CASE WHEN e.kind='magic-item'
            AND COALESCE(e.entry #> '{data,attunement}', 'false'::jsonb) = 'false'::jsonb
            AND e.entry #>> '{data,attunementRequirement}' IS NULL
            AND e.entry #>> '{data,attunementGate}' IS NULL
            THEN e.entry #> '{data,charges}' END AS unattuned_item_charges,
       CASE WHEN e.kind='resource' AND e.entry #>> '{data,restRecovery}'='full'
            THEN e.entry #>> '{data,recovery}' END AS resource_full_recovery
FROM disclosed d JOIN grimoria.catalog_entry_details e USING(release_id,entry_id)
CROSS JOIN LATERAL grimoria.catalog_localized_entry(e.release_id,e.entry_id,
    COALESCE((SELECT language FROM grimoria.catalog_language_preferences WHERE account_id=$2),'it')) t
ORDER BY e.pack_id,e.entry_id,e.revision,e.version
