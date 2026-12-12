SELECT custodian.pack_key AS source_pack_key,
       scene.key AS scene_id, branch.key AS branch_id, branch.value AS definition,
       provider.release_id, provider.entry_id, provider.revision,
       CASE WHEN $8::boolean THEN provider.entry #> '{data,statBlock}' END AS stat_block,
       CASE WHEN $8::boolean THEN (
           SELECT t.name
           FROM grimoria.catalog_translations t
           WHERE (t.release_id,t.entry_id)=(provider.release_id,provider.entry_id)
           ORDER BY (split_part(t.language,'-',1)=COALESCE(
                        (SELECT language FROM grimoria.catalog_language_preferences WHERE account_id=$2),
                        'it')) DESC,
                    (t.language='en') DESC, t.language
           LIMIT 1
       ) END AS name
FROM grimoria.campaign_catalog_entries chosen
JOIN grimoria.catalog_entries custodian USING(release_id,entry_id)
CROSS JOIN LATERAL jsonb_each(custodian.entry #> '{data,encounterScenes}') scene
CROSS JOIN LATERAL jsonb_each(scene.value -> 'branches') branch
JOIN grimoria.catalog_relations edge
  ON (edge.release_id,edge.entry_id)=(custodian.release_id,custodian.entry_id)
 AND edge.kind='/encounterScenes/' || scene.key || '/branches/' || branch.key || '/statBlock/target'
 AND edge.target_entry_id=branch.value #>> '{statBlock,target}'
JOIN grimoria.catalog_entries provider
  ON (provider.release_id,provider.entry_id)=(edge.target_release_id,edge.target_entry_id)
WHERE chosen.campaign_id=$1
  AND (custodian.release_id,custodian.entry_id,custodian.revision)=($3,$4,$5)
  AND custodian.kind='lore'
  AND grimoria.catalog_entry_visible($1,$2,true,custodian.release_id,custodian.entry_id,custodian.visibility)
  AND scene.value ->> 'version'='1'
  AND branch.value ->> 'kind'='introduceCreature'
  AND ($6::text IS NULL OR scene.key=$6)
  AND ($7::text IS NULL OR branch.key=$7)
  AND provider.kind='creature'
  AND jsonb_typeof(provider.entry #> '{data,statBlock,hitPoints}')='number'
  AND provider.entry #> '{data,statBlock,hitPoints}' > '0'::jsonb
  AND jsonb_typeof(provider.entry #> '{data,statBlock,armorClass}')='number'
  AND provider.entry #> '{data,statBlock,armorClassFormula}' IS NULL
  AND grimoria.catalog_dependency_visible($1,$2,true,provider.release_id,provider.entry_id,provider.visibility,false)
ORDER BY scene.key, branch.key
