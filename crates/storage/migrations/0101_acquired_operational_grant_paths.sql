-- Project the acquired edges as well as their targets. Distinct paths from one
-- exact source may have independent disclosures. Older reports without a path
-- can prove a grant only when its source and target identify exactly one edge.
CREATE FUNCTION grimoria.catalog_sheet_grant_bindings(campaign uuid, account uuid, is_dm boolean, sheet_character uuid)
RETURNS TABLE (release_id uuid, entry_id text, source_release_id uuid, source_entry_id text,
               grant_path text, recorded_path text) LANGUAGE sql STABLE AS $$
WITH RECURSIVE visible_pins AS MATERIALIZED (
    SELECT e.release_id,e.entry_id,e.visibility,e.operational,
           jsonb_build_object('packId',e.pack_id,'packVersion',e.version,'entryId',e.entry_id,'revision',e.revision) AS ref
    FROM grimoria.catalog_references p JOIN grimoria.catalog_entry_details e
      ON (e.release_id,e.entry_id,e.revision)=(p.release_id,p.entry_id,p.revision)
    JOIN grimoria.catalog_releases r ON r.id=e.release_id
    WHERE p.campaign_id=$1 AND p.character_id=$4 AND ($3 OR p.account_id=$2)
      AND (r.campaign_id IS NULL OR r.campaign_id=$1)
      AND (e.operational OR grimoria.catalog_entry_visible($1,$2,$3,e.release_id,e.entry_id,e.visibility))
      AND NOT EXISTS (
          SELECT FROM grimoria.campaign_catalog_entries current
          WHERE current.campaign_id=$1 AND current.entry_id=e.entry_id
            AND NOT grimoria.catalog_entry_visible($1,$2,$3,current.release_id,current.entry_id,current.visibility)
      )
), sheet AS MATERIALIZED (
    SELECT evaluation,build FROM grimoria.character_sheets WHERE campaign_id=$1 AND character_id=$4
      AND ($3 OR account_id=$2) AND EXISTS (SELECT FROM visible_pins v WHERE v.operational)
), actual_grants AS MATERIALIZED (
    SELECT g->'source' AS owner,g->'benefit'->'entry' AS target,g->>'grantPath' AS path
    FROM sheet s CROSS JOIN LATERAL jsonb_array_elements(coalesce(s.evaluation->'grants','[]')) g
    WHERE g->'benefit'->>'kind'='entry'
    UNION
    SELECT origin->'source',g->'benefit'->'entry',origin->>'grantPath'
    FROM sheet s CROSS JOIN LATERAL jsonb_array_elements(coalesce(s.evaluation->'grants','[]')) g
    CROSS JOIN LATERAL jsonb_array_elements(coalesce(g->'alsoGrantedBy','[]')) origin
    WHERE g->'benefit'->>'kind'='entry'
    UNION
    SELECT spell->'source',spell->'entry',spell->>'grantPath'
    FROM sheet s CROSS JOIN LATERAL jsonb_array_elements(coalesce(s.evaluation->'alwaysPreparedSpells','[]')) spell
), acquired AS MATERIALIZED (
    SELECT owner.release_id,owner.entry_id,destination.release_id AS target_release_id,
           destination.entry_id AS target_entry_id,destination.visibility,destination.operational,g.path,
           owner.operational OR destination.operational AS scoped
    FROM actual_grants g JOIN visible_pins owner ON owner.ref=g.owner
    JOIN visible_pins destination ON destination.ref=g.target
), actual_edges AS MATERIALIZED (
    SELECT g.release_id,g.entry_id,g.target_release_id,g.target_entry_id,
           NULL::text AS grant_path,g.path AS recorded_path
    FROM acquired g WHERE NOT g.scoped
    UNION
    SELECT g.release_id,g.entry_id,g.target_release_id,g.target_entry_id,r.kind,g.path
    FROM acquired g JOIN grimoria.catalog_relations r
      ON (r.release_id,r.entry_id,r.target_release_id,r.target_entry_id)=
         (g.release_id,g.entry_id,g.target_release_id,g.target_entry_id)
    WHERE g.scoped AND (r.kind='grants' OR r.kind ~ '/grants/[0-9]+/entry/target$')
      AND (g.path=r.kind OR (g.path IS NULL AND NOT EXISTS (
          SELECT FROM grimoria.catalog_relations alternate
          WHERE (alternate.release_id,alternate.entry_id,alternate.target_entry_id)=
                (r.release_id,r.entry_id,r.target_entry_id)
            AND (alternate.kind,alternate.target_release_id)<>(r.kind,r.target_release_id)
            AND (alternate.kind='grants' OR alternate.kind ~ '/grants/[0-9]+/entry/target$')
      )))
      AND (NOT g.operational OR grimoria.catalog_operational_grant_visible(
          $1,$2,$3,$4,g.release_id,g.entry_id,r.kind,g.target_release_id,g.target_entry_id,g.visibility,true))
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
SELECT v.release_id,v.entry_id,NULL::uuid,NULL::text,NULL::text,NULL::text FROM visible_pins v WHERE NOT v.operational
UNION ALL
SELECT edge.target_release_id,edge.target_entry_id,edge.release_id,edge.entry_id,edge.grant_path,edge.recorded_path
FROM actual_edges edge JOIN reachable d USING(release_id,entry_id)
WHERE edge.grant_path IS NOT NULL
$$;

CREATE OR REPLACE FUNCTION grimoria.catalog_sheet_disclosed_entries(campaign uuid, account uuid, is_dm boolean, sheet_character uuid)
RETURNS TABLE (release_id uuid, entry_id text) LANGUAGE sql STABLE AS $$
    SELECT DISTINCT b.release_id,b.entry_id FROM grimoria.catalog_sheet_grant_bindings($1,$2,$3,$4) b
$$;
