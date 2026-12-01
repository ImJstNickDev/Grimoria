, edges AS (
    SELECT rel.kind,rel.target_entry_id,rel.target_release_id,t.revision
    FROM chosen c JOIN grimoria.catalog_relations rel USING(release_id,entry_id)
    JOIN authorized a ON a.release_id=rel.target_release_id AND a.entry_id=rel.target_entry_id
    JOIN grimoria.catalog_entries t ON (t.release_id,t.entry_id)=(a.release_id,a.entry_id)
    -- Historical pins resolve only when reading a historical entry. They cannot
    -- restore an excluded book to an active option or to a builder list.
    WHERE NOT c.is_current OR EXISTS (SELECT FROM visible v
        WHERE (v.release_id,v.entry_id)=(t.release_id,t.entry_id))
)
SELECT e.release_id, l.summary, l.description, e.entry,
    ARRAY(SELECT DISTINCT target_entry_id FROM edges) AS allowed_targets,
    to_jsonb(ARRAY(
        SELECT jsonb_build_object('kind',kind,'target',target_entry_id,
                                  'releaseId',target_release_id,'revision',revision,
                                  'name',target.summary->'name','language',target.summary->'language')
        FROM edges CROSS JOIN LATERAL grimoria.catalog_localized_entry(target_release_id,target_entry_id,$7) target
        WHERE left(kind,1)<>'/' ORDER BY kind,target_entry_id
    )) AS relations
FROM chosen c JOIN grimoria.catalog_entries e USING(release_id,entry_id)
CROSS JOIN LATERAL grimoria.catalog_localized_entry(c.release_id,c.entry_id,$7) l
