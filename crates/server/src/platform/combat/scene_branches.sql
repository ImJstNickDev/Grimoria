SELECT custodian.pack_key AS source_pack_key,
       scene.key AS scene_id, branch.key AS branch_id, branch.value AS definition,
       pinned.providers
FROM grimoria.campaign_catalog_entries chosen
JOIN grimoria.catalog_entries custodian USING(release_id,entry_id)
CROSS JOIN LATERAL jsonb_each(custodian.entry #> '{data,encounterScenes}') scene
CROSS JOIN LATERAL jsonb_each(scene.value -> 'branches') branch
JOIN LATERAL (
    SELECT jsonb_agg(jsonb_build_object(
        'slotId', slot.id,
        'reference', jsonb_build_object('releaseId', provider.release_id,
                                        'entryId', provider.entry_id,
                                        'revision', provider.revision),
        'data', CASE WHEN $8::boolean THEN
                    CASE provider.kind
                      WHEN 'creature' THEN provider.entry #> '{data,statBlock}'
                      WHEN 'vehicle' THEN provider.entry -> 'data'
                    END
                END,
        'name', CASE WHEN $8::boolean THEN (
            SELECT t.name
            FROM grimoria.catalog_translations t
            WHERE (t.release_id,t.entry_id)=(provider.release_id,provider.entry_id)
            ORDER BY (split_part(t.language,'-',1)=COALESCE(
                         (SELECT language FROM grimoria.catalog_language_preferences WHERE account_id=$2),
                         'it')) DESC,
                     (t.language='en') DESC, t.language
            LIMIT 1
        ) END
    ) ORDER BY slot.id) AS providers
    FROM (
        SELECT NULL::text AS id, 'creature' AS kind,
               '/statBlock/target' AS path, branch.value #>> '{statBlock,target}' AS target
        WHERE branch.value ->> 'kind'='introduceCreature'
        UNION ALL
        SELECT NULL, 'vehicle', '/vehicle/target', branch.value #>> '{vehicle,target}'
        WHERE branch.value ->> 'kind'='introduceVehicle'
        UNION ALL
        SELECT member.key, 'creature', '/slots/' || member.key || '/statBlock/target',
               member.value #>> '{statBlock,target}'
        FROM jsonb_each(branch.value -> 'slots') member
        WHERE branch.value ->> 'kind'='introduceCreatures'
    ) slot
    LEFT JOIN grimoria.catalog_relations edge
      ON (edge.release_id,edge.entry_id)=(custodian.release_id,custodian.entry_id)
     AND edge.kind='/encounterScenes/' || scene.key || '/branches/' || branch.key || slot.path
     AND edge.target_entry_id=slot.target
    LEFT JOIN grimoria.catalog_entries provider
      ON (provider.release_id,provider.entry_id)=(edge.target_release_id,edge.target_entry_id)
     AND provider.kind=slot.kind
     AND (provider.kind='vehicle' OR (
          jsonb_typeof(provider.entry #> '{data,statBlock,hitPoints}')='number'
          AND provider.entry #> '{data,statBlock,hitPoints}' > '0'::jsonb
          AND jsonb_typeof(provider.entry #> '{data,statBlock,armorClass}')='number'
          AND provider.entry #> '{data,statBlock,armorClassFormula}' IS NULL))
     AND grimoria.catalog_dependency_visible($1,$2,true,provider.release_id,provider.entry_id,provider.visibility,false)
    -- Removing an inaccessible provider must hide the whole alternative.
    HAVING count(*) > 0 AND count(provider.entry_id)=count(*)
) pinned ON true
WHERE chosen.campaign_id=$1
  AND (custodian.release_id,custodian.entry_id,custodian.revision)=($3,$4,$5)
  AND custodian.kind='lore'
  AND grimoria.catalog_entry_visible($1,$2,true,custodian.release_id,custodian.entry_id,custodian.visibility)
  AND scene.value ->> 'version'='1'
  AND ($6::text IS NULL OR scene.key=$6)
  AND ($7::text IS NULL OR branch.key=$7)
ORDER BY scene.key, branch.key
