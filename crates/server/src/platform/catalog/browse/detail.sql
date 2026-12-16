, edges AS (
    SELECT rel.kind,rel.target_entry_id,rel.target_release_id,t.revision
    FROM chosen c JOIN grimoria.catalog_relations rel USING(release_id,entry_id)
    JOIN authorized a ON a.release_id=rel.target_release_id AND a.entry_id=rel.target_entry_id
    JOIN grimoria.catalog_entries t ON (t.release_id,t.entry_id)=(a.release_id,a.entry_id)
    -- Historical pins resolve only when reading a historical entry. They cannot
    -- restore an excluded book to an active option or to a builder list.
    WHERE rel.kind NOT LIKE '/encounterScenes/%'
      AND (NOT c.is_current OR EXISTS (SELECT FROM visible v
        WHERE (v.release_id,v.entry_id)=(t.release_id,t.entry_id)))
)
, price_currencies AS (
    SELECT a.release_id,a.entry_id,e.entry
    FROM authorized a JOIN grimoria.catalog_entries e USING(release_id,entry_id)
    WHERE e.kind='currency' AND (
        NOT (SELECT is_current FROM chosen)
        OR EXISTS (SELECT FROM visible v WHERE (v.release_id,v.entry_id)=(a.release_id,a.entry_id))
    )
)
SELECT v.release_id, l.summary, l.description, v.entry,
    coalesce(price.value, CASE WHEN price.custom_amount IS NOT NULL THEN (
        SELECT jsonb_strip_nulls(jsonb_build_object(
            'amount', price.custom_amount, 'symbol', price.custom_symbol, 'name', currency.summary->'name'
        ))
        FROM grimoria.catalog_localized_entry(price.currency_release,price.currency_entry,$7) currency
    ) END) AS price,
    ARRAY(SELECT DISTINCT target_entry_id FROM edges) AS allowed_targets,
    ARRAY(
        SELECT DISTINCT t.entry_id FROM grimoria.catalog_relations rel
        JOIN grimoria.catalog_entries t ON (t.release_id,t.entry_id)=(rel.target_release_id,rel.target_entry_id)
        JOIN grimoria.catalog_releases r ON r.id=t.release_id
        WHERE v.kind='table' AND (rel.release_id,rel.entry_id)=(v.release_id,v.entry_id)
          AND rel.kind LIKE '/rows/%'
          AND (r.campaign_id IS NULL OR r.campaign_id=$1)
          AND NOT t.operational
          AND grimoria.catalog_entry_visible($1,$2,$3,t.release_id,t.entry_id,t.visibility)
          AND NOT EXISTS (
              SELECT FROM grimoria.campaign_catalog_entries current
              WHERE current.campaign_id=$1 AND current.entry_id=t.entry_id
                AND NOT EXISTS (SELECT FROM visible visible_target WHERE visible_target.entry_id=current.entry_id)
          )
    ) AS readable_table_targets,
    to_jsonb(ARRAY(
        SELECT jsonb_build_object('kind',kind,'target',target_entry_id,
                                  'releaseId',target_release_id,'revision',revision,
                                  'name',target.summary->'name','language',target.summary->'language')
        FROM edges CROSS JOIN LATERAL grimoria.catalog_localized_entry(target_release_id,target_entry_id,$7) target
        WHERE left(kind,1)<>'/' ORDER BY kind,target_entry_id
    )) AS relations,
    CASE WHEN $10::bool THEN to_jsonb(ARRAY(
        SELECT jsonb_build_object('target',edge.target_entry_id,'releaseId',edge.target_release_id,
                                  'revision',edge.revision,'name',target.summary->'name',
                                  'packId',target.summary->'packId','packVersion',target.summary->'version')
        FROM (SELECT DISTINCT target_entry_id,target_release_id,revision FROM edges) edge
        CROSS JOIN LATERAL grimoria.catalog_localized_entry(edge.target_release_id,edge.target_entry_id,$7) target
        ORDER BY edge.target_entry_id,edge.target_release_id
    )) ELSE '[]'::jsonb END AS links,
    CASE WHEN $10::bool AND c.is_current AND v.kind='magic-item'
    THEN to_jsonb(ARRAY(
        SELECT jsonb_build_object('target',e.entry_id,'releaseId',e.release_id,
                                  'revision',e.revision,'name',target.summary->'name',
                                  'packId',target.summary->'packId','packVersion',target.summary->'version')
        FROM grimoria.catalog_relations rel
        JOIN visible a ON (a.release_id,a.entry_id)=(rel.release_id,rel.entry_id)
        JOIN grimoria.catalog_entries e ON (e.release_id,e.entry_id)=(a.release_id,a.entry_id)
        CROSS JOIN LATERAL grimoria.catalog_localized_entry(e.release_id,e.entry_id,$7) target
        WHERE (rel.target_release_id,rel.target_entry_id)=(c.release_id,c.entry_id)
          AND rel.kind='variantOf' AND e.kind='magic-item' AND NOT e.operational
          AND e.entry #> '{data,variantSelection,version}' IS DISTINCT FROM '1'::jsonb
        ORDER BY target.summary->>'name',e.entry_id,e.release_id
    )) ELSE '[]'::jsonb END AS variants
FROM chosen c JOIN grimoria.catalog_entries v USING(release_id,entry_id)
CROSS JOIN LATERAL grimoria.catalog_localized_entry(c.release_id,c.entry_id,$7) l
