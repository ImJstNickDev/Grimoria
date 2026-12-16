-- An operational pin is disclosed only if a visible acquired grant reaches it.
-- Inventory and the sheet consult the same exact path and live revelations.
CREATE FUNCTION grimoria.catalog_sheet_disclosed_entries(campaign uuid, account uuid, is_dm boolean, sheet_character uuid)
RETURNS TABLE (release_id uuid, entry_id text) LANGUAGE sql STABLE AS $$
WITH RECURSIVE visible_pins AS MATERIALIZED (
    SELECT e.release_id,e.entry_id,e.revision,e.operational,
           jsonb_build_object('packId',e.pack_id,'packVersion',e.version,'entryId',e.entry_id,'revision',e.revision) AS ref
    FROM grimoria.catalog_references p JOIN grimoria.catalog_entry_details e
      ON (e.release_id,e.entry_id,e.revision)=(p.release_id,p.entry_id,p.revision)
    JOIN grimoria.catalog_releases r ON r.id=e.release_id
    WHERE p.campaign_id=$1 AND p.character_id=$4 AND ($3 OR p.account_id=$2)
      AND (r.campaign_id IS NULL OR r.campaign_id=$1)
      AND grimoria.catalog_entry_visible($1,$2,$3,e.release_id,e.entry_id,e.visibility)
      AND (NOT e.operational
           OR grimoria.catalog_dependency_visible($1,$2,$3,e.release_id,e.entry_id,e.visibility,true))
      AND NOT EXISTS (
          SELECT FROM grimoria.campaign_catalog_entries current
          WHERE current.campaign_id=$1 AND current.entry_id=e.entry_id
            AND NOT grimoria.catalog_entry_visible($1,$2,$3,current.release_id,current.entry_id,current.visibility)
      )
), sheet AS MATERIALIZED (
    SELECT evaluation,build FROM grimoria.character_sheets WHERE campaign_id=$1 AND character_id=$4
      AND ($3 OR account_id=$2) AND EXISTS (SELECT FROM visible_pins v WHERE v.operational)
), actual_grants AS MATERIALIZED (
    SELECT g->'source' AS owner,g->'benefit'->'entry' AS target
    FROM sheet s CROSS JOIN LATERAL jsonb_array_elements(coalesce(s.evaluation->'grants','[]')) g
    UNION
    SELECT origin->'source',g->'benefit'->'entry'
    FROM sheet s CROSS JOIN LATERAL jsonb_array_elements(coalesce(s.evaluation->'grants','[]')) g
    CROSS JOIN LATERAL jsonb_array_elements(coalesce(g->'alsoGrantedBy','[]')) origin
    UNION
    SELECT spell->'source',spell->'entry'
    FROM sheet s CROSS JOIN LATERAL jsonb_array_elements(coalesce(s.evaluation->'alwaysPreparedSpells','[]')) spell
), actual_edges AS MATERIALIZED (
    SELECT owner.release_id,owner.entry_id,destination.release_id AS target_release_id,destination.entry_id AS target_entry_id
    FROM actual_grants g JOIN visible_pins owner ON owner.ref=g.owner
    JOIN visible_pins destination ON destination.ref=g.target
    WHERE NOT (owner.operational OR destination.operational) OR EXISTS (
        SELECT FROM grimoria.catalog_relations r
        WHERE (r.release_id,r.entry_id)=(owner.release_id,owner.entry_id)
          AND (r.target_release_id,r.target_entry_id)=(destination.release_id,destination.entry_id)
          AND (r.kind='grants' OR r.kind ~ '/grants/[0-9]+/entry/target$')
    )
), reachable(release_id,entry_id) AS (
    SELECT v.release_id,v.entry_id FROM visible_pins v WHERE NOT v.operational AND (
        NOT EXISTS (SELECT FROM actual_grants g WHERE g.target=v.ref)
        OR EXISTS (SELECT FROM sheet s WHERE v.ref IN (s.build->'species',s.build->'background')
                   OR s.build->'classes' @> jsonb_build_array(v.ref))
    )
    UNION
    SELECT edge.target_release_id,edge.target_entry_id
    FROM reachable d JOIN actual_edges edge USING(release_id,entry_id)
)
SELECT v.release_id,v.entry_id FROM visible_pins v WHERE NOT v.operational
UNION ALL
SELECT v.release_id,v.entry_id FROM visible_pins v JOIN reachable d USING(release_id,entry_id)
WHERE v.operational
$$;
