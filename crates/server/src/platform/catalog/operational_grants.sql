WITH sheet AS MATERIALIZED (
    SELECT build,evaluation FROM grimoria.character_sheets WHERE campaign_id=$1 AND character_id=$3
), acquired AS (
    SELECT pin.ref FROM sheet s
    CROSS JOIN LATERAL jsonb_array_elements(jsonb_build_array(s.build->'species',s.build->'background')
        || coalesce(s.build->'classes','[]')) pin(ref)
    UNION
    SELECT g->'benefit'->'entry' FROM sheet s CROSS JOIN LATERAL jsonb_array_elements(coalesce(s.evaluation->'grants','[]')) g
    WHERE g->'benefit'->>'kind'='entry'
), candidates AS MATERIALIZED (
    SELECT e.release_id AS source_release,e.entry_id AS source_entry,r.kind AS path,
           target.release_id AS target_release,target.entry_id AS target_entry
    FROM acquired a JOIN grimoria.catalog_entry_details e
      ON (e.pack_id,e.version,e.entry_id,e.revision)=(a.ref->>'packId',a.ref->>'packVersion',a.ref->>'entryId',(a.ref->>'revision')::int)
    JOIN grimoria.catalog_sheet_disclosed_entries($1,$2,true,$3) pin ON (pin.release_id,pin.entry_id)=(e.release_id,e.entry_id)
    JOIN grimoria.campaign_catalog_packs pack ON pack.campaign_id=$1 AND pack.release_id=e.release_id
    JOIN grimoria.catalog_relations r ON (r.release_id,r.entry_id)=(e.release_id,e.entry_id)
    JOIN grimoria.catalog_entries target ON (target.release_id,target.entry_id)=(r.target_release_id,r.target_entry_id)
    WHERE (r.kind='grants' OR r.kind ~ '^/(levels/[0-9]+/)?grants/[0-9]+/entry/target$')
      AND target.operational AND target.visibility='dm'
      AND grimoria.catalog_dependency_visible($1,$2,true,target.release_id,target.entry_id,target.visibility,false)
      -- Evaluation records an acquired target once per source. Until it also
      -- records its exact path, a receipt must identify an unambiguous grant.
      AND NOT EXISTS (
          SELECT FROM grimoria.catalog_relations alternate
          WHERE (alternate.release_id,alternate.entry_id,alternate.target_entry_id)=
                (r.release_id,r.entry_id,r.target_entry_id)
            AND (alternate.kind,alternate.target_release_id)<>(r.kind,r.target_release_id)
            AND (alternate.kind='grants' OR alternate.kind ~ '/grants/[0-9]+/entry/target$')
      )
), saved AS (
    SELECT source_release_id AS source_release,source_entry_id AS source_entry,grant_path AS path,
           target_release_id AS target_release,target_entry_id AS target_entry,revoked_at IS NULL AS revealed
    FROM grimoria.catalog_operational_grant_revelations
    WHERE campaign_id=$1 AND character_id=$3 AND membership_joined_at=$4
), choices AS (
    SELECT source_release,source_entry,path,target_release,target_entry,
           c.source_release IS NOT NULL AS available,coalesce(s.revealed,false) AS revealed
    FROM candidates c FULL JOIN saved s USING(source_release,source_entry,path,target_release,target_entry)
)
SELECT jsonb_build_object('releaseId',e.release_id,'entryId',e.entry_id,'revision',e.revision) AS source,
       jsonb_build_object('releaseId',target.release_id,'entryId',target.entry_id,'revision',target.revision) AS target,
       src.summary->>'name' AS source_name,dst.summary->>'name' AS target_name,
       c.path,c.available,c.revealed
FROM choices c
JOIN grimoria.catalog_entries e ON (e.release_id,e.entry_id)=(c.source_release,c.source_entry)
JOIN grimoria.catalog_entries target ON (target.release_id,target.entry_id)=(c.target_release,c.target_entry)
CROSS JOIN LATERAL (SELECT coalesce((SELECT language FROM grimoria.catalog_language_preferences WHERE account_id=$2),'it') AS language) l
CROSS JOIN LATERAL grimoria.catalog_localized_entry(e.release_id,e.entry_id,l.language) src
CROSS JOIN LATERAL grimoria.catalog_localized_entry(target.release_id,target.entry_id,l.language) dst
ORDER BY source_name,target_name,c.path
