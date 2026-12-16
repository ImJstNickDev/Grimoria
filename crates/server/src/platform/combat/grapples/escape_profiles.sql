WITH visible AS MATERIALIZED (
    SELECT release_id, entry_id, revision, pack_id, version, kind, entry
    FROM grimoria.catalog_visible_entries($1,$2,true)
)
SELECT e.entry_id AS escape_id,e.release_id AS escape_release,e.revision AS escape_revision,
       g.entry_id AS grapple_id,g.release_id AS grapple_release,g.revision AS grapple_revision,
       c.entry_id AS condition_id,c.release_id AS condition_release,c.revision AS condition_revision,
       c.pack_id AS condition_pack,c.version AS condition_version,
       coalesce(label.name,e.entry_id) AS name
FROM visible e
JOIN grimoria.catalog_relations ag ON (ag.release_id,ag.entry_id)=(e.release_id,e.entry_id)
    AND ag.kind='/grappleEscape/grappleAction/target'
JOIN visible g ON (g.release_id,g.entry_id)=(ag.target_release_id,ag.target_entry_id)
JOIN grimoria.catalog_relations ac ON (ac.release_id,ac.entry_id)=(e.release_id,e.entry_id)
    AND ac.kind='/grappleEscape/condition/target'
JOIN visible c ON (c.release_id,c.entry_id)=(ac.target_release_id,ac.target_entry_id)
LEFT JOIN LATERAL (
    SELECT t.name FROM grimoria.catalog_translations t
    WHERE (t.release_id,t.entry_id)=(e.release_id,e.entry_id)
    ORDER BY (t.language='it') DESC,t.language LIMIT 1
) label ON true
WHERE e.kind='action' AND e.entry#>>'{data,economy}'='action'
  AND e.entry#>'{data,grappleEscape,version}'='1'::jsonb
  AND e.entry#>>'{data,grappleEscape,kind}'='opposedSkillCheck'
  AND e.entry#>>'{data,grappleEscape,grappleAction,target}'=g.entry_id
  AND e.entry#>>'{data,grappleEscape,condition,target}'=c.entry_id
  AND g.kind='action' AND g.entry#>>'{data,economy}'='action' AND NOT (g.entry->'data' ? 'grappleEscape')
  AND c.kind='condition'
  AND ((c.entry#>>'{data,effectLifecycle,condition,kind}'='grappled'
        AND c.entry#>>'{data,effectLifecycle,condition,edition}'='2014')
       OR (c.pack_id='official.phb-2014' AND c.entry_id='condition.phb-2014.condition-grappled'
           AND c.entry#>'{data,effectLifecycle,condition}' IS NULL))
ORDER BY e.pack_id,e.entry_id
