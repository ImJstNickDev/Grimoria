WITH RECURSIVE requested AS (
    SELECT "packId", "packVersion", "entryId", revision
    FROM jsonb_to_recordset($4) AS refs("packId" text,"packVersion" text,"entryId" text,revision integer)
), candidates AS MATERIALIZED (
    SELECT e.release_id, e.entry_id, e.entry #> '{data,spellcasting}' AS casting
    FROM requested q
    JOIN grimoria.catalog_releases r ON (r.pack_id,r.version)=(q."packId",q."packVersion")
    JOIN grimoria.catalog_entries e ON (e.release_id,e.entry_id,e.revision)=(r.id,q."entryId",q.revision)
    WHERE (r.campaign_id IS NULL OR r.campaign_id=$1) AND e.kind='class' AND NOT e.operational
), wanted_tracks AS (
    SELECT slot #>> '{progression,target}' AS entry_id
    FROM candidates c CROSS JOIN LATERAL jsonb_array_elements(
        CASE WHEN jsonb_typeof(c.casting->'slots')='array' THEN c.casting->'slots' ELSE '[]'::jsonb END
    ) slot
    UNION SELECT casting #>> '{pact,count,target}' FROM candidates
    UNION SELECT casting #>> '{pact,level,target}' FROM candidates
), wanted AS (
    SELECT entry_id FROM candidates UNION SELECT entry_id FROM wanted_tracks WHERE entry_id IS NOT NULL
), current AS MATERIALIZED (
    SELECT e.release_id,e.entry_id,e.pack_id,e.version,e.revision,e.kind,
           grimoria.catalog_entry_visible($1,$2,false,e.release_id,e.entry_id,e.visibility) AS visible
    FROM grimoria.campaign_catalog_entries e JOIN wanted USING(entry_id)
    WHERE e.campaign_id=$1
), sheet_pins AS MATERIALIZED (
    SELECT e.release_id,e.entry_id,r.pack_id,r.version,e.revision,e.kind,e.visibility,e.operational
    FROM grimoria.catalog_references pin
    JOIN wanted USING(entry_id)
    JOIN grimoria.catalog_entries e USING(release_id,entry_id,revision)
    JOIN grimoria.catalog_releases r ON r.id=pin.release_id
    WHERE pin.campaign_id=$1 AND pin.account_id=$2 AND pin.character_id=$3
      AND (r.campaign_id IS NULL OR r.campaign_id=$1)
), available AS MATERIALIZED (
    SELECT e.release_id,e.entry_id,e.kind FROM current e
    WHERE e.visible AND NOT EXISTS (
        SELECT FROM sheet_pins p
        WHERE (p.pack_id,p.version,p.entry_id,p.revision)=(e.pack_id,e.version,e.entry_id,e.revision)
          AND p.release_id<>e.release_id
    )
), historical_pins AS MATERIALIZED (
    SELECT p.release_id,p.entry_id,p.kind FROM sheet_pins p
    WHERE NOT p.operational AND grimoria.catalog_entry_visible($1,$2,false,p.release_id,p.entry_id,p.visibility)
      AND NOT EXISTS (SELECT FROM current e WHERE e.entry_id=p.entry_id AND NOT e.visible)
), classes AS MATERIALIZED (
    SELECT e.release_id,e.entry_id,true AS selectable
    FROM candidates c JOIN available e USING(release_id,entry_id)
    UNION
    SELECT p.release_id,p.entry_id,e.release_id IS NOT NULL
    FROM candidates c JOIN historical_pins p USING(release_id,entry_id)
    LEFT JOIN available e USING(release_id,entry_id)
), tracks AS (
    SELECT e.release_id,e.entry_id,true AS selectable
    FROM available e JOIN wanted_tracks t USING(entry_id)
    WHERE e.kind='progression'
    UNION
    SELECT p.release_id,p.entry_id,e.release_id IS NOT NULL
    FROM historical_pins p JOIN wanted_tracks t USING(entry_id)
    LEFT JOIN available e USING(release_id,entry_id)
    WHERE p.kind='progression'
    UNION
    -- Historical casting may still use the progression from its exact release.
    SELECT e.release_id,e.entry_id,a.release_id IS NOT NULL
    FROM classes c JOIN grimoria.catalog_relations link USING(release_id,entry_id)
    JOIN grimoria.catalog_entries e ON (e.release_id,e.entry_id)=(link.target_release_id,link.target_entry_id)
    JOIN grimoria.catalog_releases r ON r.id=e.release_id
    JOIN wanted_tracks t ON t.entry_id=e.entry_id
    LEFT JOIN available a ON (a.release_id,a.entry_id)=(e.release_id,e.entry_id)
    WHERE NOT c.selectable AND e.kind='progression' AND NOT e.operational
      AND link.kind ~ '^/spellcasting/(slots/[0-9]+/progression|pact/(count|level))/target$'
      AND (r.campaign_id IS NULL OR r.campaign_id=$1)
      AND grimoria.catalog_entry_visible($1,$2,false,e.release_id,e.entry_id,e.visibility)
      AND NOT EXISTS (SELECT FROM current active WHERE active.entry_id=e.entry_id AND NOT active.visible)
), release_dependencies(root, dependency) AS (
    SELECT c.release_id,d.dependency_release_id FROM classes c JOIN grimoria.catalog_dependencies d USING(release_id)
    UNION
    SELECT t.root,d.dependency_release_id FROM release_dependencies t
    JOIN grimoria.catalog_dependencies d ON d.release_id=t.dependency
), dependencies AS (
    SELECT t.root,jsonb_object_agg(r.pack_id,r.version) AS versions
    FROM release_dependencies t JOIN grimoria.catalog_releases r ON r.id=t.dependency
    WHERE r.campaign_id IS NULL OR r.campaign_id=$1
    GROUP BY t.root
), selected AS (
    SELECT * FROM classes UNION ALL SELECT * FROM tracks
), locale AS (
    SELECT coalesce((SELECT language FROM grimoria.catalog_language_preferences WHERE account_id=$2),'it') AS language
)
SELECT e.pack_id,e.version,e.entry_id,e.revision,e.kind,l.name,e.edition,r.homebrew,e.entry->'data' AS data,
       coalesce(d.versions,'{}'::jsonb) AS dependencies,s.selectable
FROM selected s JOIN grimoria.catalog_entry_details e USING(release_id,entry_id)
JOIN grimoria.catalog_releases r ON r.id=s.release_id
LEFT JOIN dependencies d ON d.root=s.release_id
CROSS JOIN locale
CROSS JOIN LATERAL (
    SELECT t.name FROM grimoria.catalog_translations t
    WHERE (t.release_id,t.entry_id)=(e.release_id,e.entry_id)
      AND (split_part(t.language,'-',1)=locale.language OR t.language='en')
    ORDER BY (t.language=locale.language) DESC,
             (split_part(t.language,'-',1)=locale.language) DESC,t.language
    LIMIT 1
) l
ORDER BY s.selectable DESC,e.pack_id,e.version,e.entry_id,e.revision
