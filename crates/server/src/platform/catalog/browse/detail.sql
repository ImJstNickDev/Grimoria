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
    WHERE a.entry_id=$4 AND ($5::uuid IS NULL OR a.release_id=$5)
      AND ($7::int IS NULL OR e.revision=$7)
      AND (v.release_id IS NOT NULL OR $5 IS NOT NULL OR $7 IS NOT NULL)
    ORDER BY (v.release_id IS NOT NULL) DESC, a.release_id LIMIT 1
), edges AS (
    SELECT rel.kind,rel.target_entry_id,rel.target_release_id,t.revision
    FROM chosen c JOIN grimoria.catalog_relations rel USING(release_id,entry_id)
    JOIN authorized a ON a.release_id=rel.target_release_id AND a.entry_id=rel.target_entry_id
    JOIN grimoria.catalog_entries t ON (t.release_id,t.entry_id)=(a.release_id,a.entry_id)
    -- Historical pins resolve only when reading a historical entry. They cannot
    -- restore an excluded book to an active option or to a builder list.
    WHERE NOT c.is_current OR EXISTS (SELECT FROM visible v
        WHERE (v.release_id,v.entry_id)=(t.release_id,t.entry_id))
)
SELECT l.summary, l.description, e.entry,
    ARRAY(SELECT DISTINCT target_entry_id FROM edges) AS allowed_targets,
    to_jsonb(ARRAY(
        SELECT jsonb_build_object('kind',kind,'target',target_entry_id,
                                  'releaseId',target_release_id,'revision',revision,
                                  'name',target.summary->'name','language',target.summary->'language')
        FROM edges CROSS JOIN LATERAL grimoria.catalog_localized_entry(target_release_id,target_entry_id,$6) target
        WHERE left(kind,1)<>'/' ORDER BY kind,target_entry_id
    )) AS relations
FROM chosen c JOIN grimoria.catalog_entries e USING(release_id,entry_id)
CROSS JOIN LATERAL grimoria.catalog_localized_entry(c.release_id,c.entry_id,$6) l
