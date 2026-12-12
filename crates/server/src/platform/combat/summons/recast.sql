WITH replacement AS (
    SELECT c.character_id, e.pack_key, e.entry_id
    FROM grimoria.magic_casts c
    JOIN grimoria.catalog_entries e ON e.release_id = c.spell_release_id
        AND e.entry_id = c.selection #>> '{spell,entryId}'
    WHERE c.id = $2 AND c.campaign_id = $1 AND c.status = 'confirmed'
      AND c.selection->>'reactionId' IS NULL
      AND COALESCE(c.target_use_outcome = 'eligible', true)
      AND c.preview #>> '{option,metaProfile,automaticProjectiles}' IS DISTINCT FROM 'true'
      AND e.entry #>> '{data,summon,recast}' = 'replaceActive'
), superseded AS (
    UPDATE grimoria.magic_casts previous
    SET summon_superseded_by = $2
    FROM replacement next_cast, grimoria.catalog_entries previous_entry
    WHERE previous.campaign_id = $1 AND previous.id <> $2
      AND previous.character_id = next_cast.character_id
      AND previous.spell_release_id = previous_entry.release_id
      AND previous_entry.pack_key = next_cast.pack_key AND previous_entry.entry_id = next_cast.entry_id
      AND previous.selection #>> '{spell,entryId}' = previous_entry.entry_id
      AND previous_entry.entry #> '{data,summon}' IS NOT NULL
      AND previous_entry.entry #>> '{data,summon,concentrationEnd}' IS NULL
      AND previous.preview #>> '{option,concentration}' IS DISTINCT FROM 'true'
      AND previous.summon_superseded_by IS NULL AND previous.status IN ('confirmed', 'resolved')
      AND previous.selection->>'reactionId' IS NULL AND NOT previous.preview ? 'sentientCasting'
      AND COALESCE(previous.target_use_outcome = 'eligible', true)
      AND NOT EXISTS (
          SELECT FROM grimoria.combat_summons applied
          WHERE applied.cast_id = previous.id
            AND (applied.ended_at IS NOT NULL OR applied.concentration_id IS NOT NULL
                 OR applied.transformed_item_id IS NOT NULL)
      )
    RETURNING previous.id
)
SELECT summon.id, summon.parked_at IS NOT NULL
FROM replacement
LEFT JOIN superseded ON true
LEFT JOIN grimoria.combat_summons summon ON summon.cast_id = superseded.id
    AND summon.campaign_id = $1 AND summon.ended_at IS NULL
