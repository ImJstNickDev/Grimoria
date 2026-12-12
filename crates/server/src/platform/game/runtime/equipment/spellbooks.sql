WITH book AS (
    SELECT release_id,entry_id FROM grimoria.catalog_entry_details
    WHERE (release_id,entry_id,version,pack_id,revision)=($1,$2,$14,$15,$16)
), contents AS (
    SELECT r.target_release_id AS release_id, r.target_entry_id AS entry_id, NULL::uuid AS written_by
    FROM book JOIN grimoria.catalog_relations r USING (release_id,entry_id)
    WHERE r.kind ~ '^/spellbookStudy/spells/[0-9]+/target$'
    UNION ALL
    SELECT spell_release_id, spell_entry_id, written_by_character_id
    FROM grimoria.inventory_spellbook_entries WHERE (campaign_id,item_id)=($3,$11) AND EXISTS (SELECT FROM book)
)
SELECT e.release_id,e.pack_id,e.version AS pack_version,e.entry_id,e.revision,
       local.summary->>'name' AS name,(e.entry #>> '{data,level}')::integer AS level,
       lower(e.entry #>> '{data,school}') AS school,contents.written_by,
       (EXISTS (SELECT FROM grimoria.catalog_relations native
               JOIN grimoria.catalog_entry_details class
                 ON (class.release_id,class.entry_id)=(native.target_release_id,native.target_entry_id)
               WHERE (native.release_id,native.entry_id)=(e.release_id,e.entry_id)
                 AND native.kind='addToSpellList' AND (class.pack_id,class.entry_id)=($6,$7)
                 AND ((contents.written_by IS NULL AND NOT $12::boolean)
                      OR (class.release_id,class.revision)=($10,$13)))
          OR EXISTS (SELECT FROM grimoria.catalog_relations native
                     WHERE (native.release_id,native.entry_id)=($10,$7)
                       AND native.kind ~ '^/spellcasting/list/entries/[0-9]+/target$'
                       AND (native.target_release_id,native.target_entry_id)=(e.release_id,e.entry_id))) AS native
FROM contents
CROSS JOIN LATERAL (
    -- Check the exact written or printed entry before expanding catalog and
    -- visibility joins. Keep this lookup scoped to one contents row.
    SELECT entry.release_id,entry.entry_id,entry.pack_id,entry.version,entry.revision,entry.entry
    FROM grimoria.catalog_entry_details entry
    WHERE (entry.release_id,entry.entry_id)=(contents.release_id,contents.entry_id)
      AND entry.kind='spell' AND (entry.entry #>> '{data,level}')::integer BETWEEN 1 AND $8
      AND ($9::text IS NULL OR lower(entry.entry #>> '{data,school}')=$9)
      AND grimoria.catalog_entry_visible($3,$4,$5,entry.release_id,entry.entry_id,entry.visibility)
      AND NOT EXISTS (SELECT FROM grimoria.campaign_catalog_entries current
                      WHERE current.campaign_id=$3 AND current.entry_id=entry.entry_id
                        AND NOT grimoria.catalog_entry_visible($3,$4,$5,current.release_id,current.entry_id,current.visibility))
    OFFSET 0
) e
CROSS JOIN LATERAL grimoria.catalog_localized_entry(e.release_id,e.entry_id,
    COALESCE((SELECT language FROM grimoria.catalog_language_preferences WHERE account_id=$4),'it')) local
ORDER BY level,name,e.entry_id,e.revision
