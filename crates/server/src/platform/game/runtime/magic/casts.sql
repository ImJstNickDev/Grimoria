WITH records AS (
SELECT cast_row.updated_at, cast_row.id AS cast_id, (cast_row.status IN ('prepared','announced','delayed','casting') OR (cast_row.status IN ('confirmed','resolved') AND (cast_row.preview #>> '{deferredMaterial,status}') IS NOT DISTINCT FROM 'pending')) AS pending, jsonb_build_object('id',cast_row.id,'intentRevision',cast_row.revision,
    'characterId',c.id,'characterName',c.name,'status',cast_row.status,
    'castAt',CASE WHEN $6 THEN cast_row.projectiles_at END,
    'selection',CASE WHEN $6 THEN cast_row.selection ELSE cast_row.selection - 'createdMaterial' END,
    'preview',((CASE WHEN $6 THEN cast_row.preview ELSE cast_row.preview - 'payments' - 'metamagicPayments' - 'createdMaterial' END)
       - CASE WHEN $3=c.id AND c.account_id=$5 AND cast_row.membership_epoch=$4
              THEN ARRAY[]::text[] ELSE ARRAY['identifiedItem'] END) #- '{option,focuses}','result',cast_row.result,
    'reaction',CASE WHEN r.id IS NOT NULL THEN jsonb_build_object('id',r.id,'trigger',r.trigger,'status',r.status,
        'resolution',CASE WHEN $6 THEN r.result END) END)
    || CASE WHEN $6 AND cast_row.target_use_outcome IS NOT NULL
       THEN jsonb_build_object('targetDisposition',cast_row.target_use_outcome) ELSE '{}'::jsonb END AS row
FROM grimoria.magic_casts cast_row
JOIN grimoria.characters c ON (c.campaign_id,c.id)=(cast_row.campaign_id,cast_row.character_id)
LEFT JOIN grimoria.spell_reactions r ON r.campaign_id=cast_row.campaign_id AND r.id=(cast_row.selection->>'reactionId')::uuid
WHERE cast_row.campaign_id=$1 AND ($7::uuid IS NULL OR cast_row.id=$7)
    AND NOT cast_row.preview ? 'sentientCasting'
    AND (cast_row.session_id IS NOT DISTINCT FROM $2 OR
        ($3::uuid IS NOT NULL AND cast_row.status IN ('confirmed','resolved') AND (cast_row.preview #>> '{deferredMaterial,status}') IS NOT DISTINCT FROM 'pending'))
    AND (($3::uuid IS NULL AND cast_row.status IN ('announced','confirmed','resolved','interrupted','delayed','casting'))
        OR (cast_row.character_id=$3 AND cast_row.membership_epoch=$4))
    AND ($6 OR NOT EXISTS (
        SELECT FROM jsonb_array_elements(jsonb_build_array(cast_row.selection->'spell',cast_row.selection->'source') || COALESCE(cast_row.selection->'metamagic','[]'::jsonb)) pin
        WHERE NOT EXISTS (SELECT FROM grimoria.catalog_entry_details e
            WHERE (e.pack_id,e.version,e.entry_id,e.revision) =
                  (pin->>'packId',pin->>'packVersion',pin->>'entryId',(pin->>'revision')::int)
            AND grimoria.catalog_entry_visible($1,$5,$6,e.release_id,e.entry_id,e.visibility)
            AND NOT EXISTS (SELECT FROM grimoria.campaign_catalog_entries current
                WHERE current.campaign_id=$1 AND current.entry_id=e.entry_id
                AND NOT grimoria.catalog_entry_visible($1,$5,$6,current.release_id,current.entry_id,current.visibility)))))
), recent AS (
    SELECT * FROM records WHERE NOT pending ORDER BY updated_at DESC,cast_id DESC LIMIT 100
)
SELECT row FROM (SELECT * FROM records WHERE pending UNION ALL SELECT * FROM recent) visible
ORDER BY updated_at DESC,cast_id DESC
