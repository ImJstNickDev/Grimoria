WITH visible AS MATERIALIZED (
    SELECT release_id,entry_id FROM grimoria.catalog_visible_entries($1,$2,$3)
), authorized AS (
    SELECT release_id,entry_id FROM visible
    UNION
    SELECT f.release_id,f.entry_id FROM grimoria.catalog_references f
    JOIN grimoria.catalog_entries e USING(release_id,entry_id)
    JOIN grimoria.catalog_releases r ON r.id=f.release_id
    WHERE f.campaign_id=$1 AND ($3 OR f.account_id=$2)
      AND (r.campaign_id IS NULL OR r.campaign_id=$1)
      AND NOT e.operational
      AND grimoria.catalog_entry_visible($1,$2,$3,e.release_id,e.entry_id,e.visibility)
      -- A public historical version cannot bypass a current restriction.
      AND NOT EXISTS (
          SELECT FROM grimoria.campaign_catalog_entries current
          WHERE current.campaign_id=$1 AND current.entry_id=f.entry_id
            AND NOT EXISTS (SELECT FROM visible v WHERE v.entry_id=current.entry_id)
      )
), chosen AS (
    SELECT a.release_id,a.entry_id, v.release_id IS NOT NULL AS is_current FROM authorized a
    JOIN grimoria.catalog_entries e USING(release_id,entry_id)
    LEFT JOIN visible v USING(release_id,entry_id)
    JOIN grimoria.catalog_releases r ON r.id=a.release_id
    WHERE a.entry_id=$4 AND ($5::uuid IS NULL OR a.release_id=$5)
      AND ($6::int IS NULL OR e.revision=$6)
      AND ($8::text IS NULL OR r.pack_id=$8)
      AND ($9::text IS NULL OR r.version=$9)
      AND (v.release_id IS NOT NULL OR $5 IS NOT NULL OR $6 IS NOT NULL OR ($8 IS NOT NULL AND $9 IS NOT NULL))
    ORDER BY (v.release_id IS NOT NULL) DESC, a.release_id LIMIT 1
)
