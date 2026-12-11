WITH sources AS (
    SELECT 'character' AS kind, s.character_id AS id, s.state->'effects' AS effects
    FROM grimoria.character_sheets s
    WHERE s.campaign_id=$1 AND s.state->'effects' IS NOT NULL
    UNION ALL
    SELECT 'creature', (p->>'id')::uuid, p->'ruleEffects'
    FROM grimoria.combat_encounters c
    CROSS JOIN LATERAL jsonb_array_elements(c.state->'participants') p
    WHERE c.campaign_id=$1 AND c.session_id=$3 AND c.ended_at IS NULL
      AND p->>'kind'<>'character' AND p->'ruleEffects' IS NOT NULL
)
INSERT INTO grimoria.magic_projectile_protections(cast_id,target_kind,target_id)
SELECT $2, s.kind, s.id
FROM sources s CROSS JOIN LATERAL jsonb_array_elements(s.effects) f
JOIN grimoria.catalog_entry_details e
  ON e.release_id=(f->>'sourceReleaseId')::uuid AND e.entry_id=f#>>'{reference,entryId}'
 AND e.pack_id=f#>>'{reference,packId}' AND e.version=f#>>'{reference,packVersion}'
 AND e.revision=(f#>>'{reference,revision}')::int
WHERE f->'operational'='true'::jsonb AND e.entry #>> '{data,castReaction,resolve}'='applySourceUntilOwnTurn'
  AND e.entry #> '{data,castReaction,on}' ? 'magicMissile'
ON CONFLICT DO NOTHING
