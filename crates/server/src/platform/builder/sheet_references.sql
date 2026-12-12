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
