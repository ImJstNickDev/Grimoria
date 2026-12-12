WITH contents AS (
    SELECT target_release_id AS release_id, target_entry_id AS entry_id, NULL::uuid AS written_by
    FROM grimoria.catalog_relations
    WHERE (release_id,entry_id)=($1,$2) AND kind ~ '^/spellbookStudy/spells/[0-9]+/target$'
    UNION ALL
    SELECT spell_release_id, spell_entry_id, written_by_character_id
    FROM grimoria.inventory_spellbook_entries WHERE (campaign_id,item_id)=($3,$11)
)
SELECT e.release_id,e.pack_id,e.version AS pack_version,e.entry_id,e.revision,
       local.summary->>'name' AS name,(e.entry #>> '{data,level}')::integer AS level,
       lower(e.entry #>> '{data,school}') AS school,contents.written_by,
       (EXISTS (SELECT FROM grimoria.catalog_relations native
               JOIN grimoria.catalog_entry_details class
                 ON (class.release_id,class.entry_id)=(native.target_release_id,native.target_entry_id)
               WHERE (native.release_id,native.entry_id)=(e.release_id,e.entry_id)
                 AND native.kind='addToSpellList' AND (class.pack_id,class.entry_id)=($6,$7))
          OR EXISTS (SELECT FROM grimoria.catalog_relations native
                     WHERE (native.release_id,native.entry_id)=($10,$7)
                       AND native.kind ~ '^/spellcasting/list/entries/[0-9]+/target$'
                       AND (native.target_release_id,native.target_entry_id)=(e.release_id,e.entry_id))) AS native
FROM contents
JOIN grimoria.catalog_entry_details e USING (release_id,entry_id)
CROSS JOIN LATERAL grimoria.catalog_localized_entry(e.release_id,e.entry_id,
    COALESCE((SELECT language FROM grimoria.catalog_language_preferences WHERE account_id=$4),'it')) local
WHERE e.kind='spell' AND (e.entry #>> '{data,level}')::integer BETWEEN 1 AND $8
  AND ($9::text IS NULL OR lower(e.entry #>> '{data,school}')=$9)
  AND grimoria.catalog_entry_visible($3,$4,$5,e.release_id,e.entry_id,e.visibility)
  AND NOT EXISTS (SELECT FROM grimoria.campaign_catalog_entries current
                  WHERE current.campaign_id=$3 AND current.entry_id=e.entry_id
                    AND NOT grimoria.catalog_entry_visible($3,$4,$5,current.release_id,current.entry_id,current.visibility))
ORDER BY level,name,e.entry_id,e.revision
