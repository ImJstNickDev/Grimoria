WITH pinned AS MATERIALIZED (
    SELECT e.*
    FROM grimoria.catalog_references p
    JOIN grimoria.catalog_entry_details e USING (release_id, entry_id, revision)
    JOIN grimoria.catalog_releases r ON r.id=e.release_id
    JOIN grimoria.catalog_releases destination ON destination.id=$5 AND destination.pack_key=r.pack_key
    WHERE p.campaign_id=$1 AND p.character_id=$2 AND e.version=$4
      AND (r.campaign_id IS NULL OR r.campaign_id=$1)
      AND p.entry_id=ANY($8)
), candidates AS MATERIALIZED (
    SELECT e.* FROM grimoria.campaign_catalog_entries e
    WHERE e.campaign_id=$1 AND e.release_id=$5 AND (
        e.entry_id IN (SELECT p.entry_id FROM pinned p)
        OR EXISTS (
            SELECT FROM grimoria.catalog_relations rel
            JOIN grimoria.catalog_releases anchor ON anchor.id=rel.target_release_id
            JOIN grimoria.catalog_releases destination ON destination.id=e.release_id
            WHERE rel.release_id=e.release_id AND rel.entry_id=e.entry_id
              AND rel.kind='revisionOf' AND anchor.pack_key=destination.pack_key
              AND rel.target_entry_id IN (SELECT p.entry_id FROM pinned p)
        )
    )
)
SELECT old.entry_id, old.revision, label.summary->>'name' AS name,
       (old.fingerprint,old.source_name) IS DISTINCT FROM (same.fingerprint,same.source_name) AS data_changed,
       successor.count AS successor_count,
       chosen.entry_id AS target_entry_id, chosen.revision AS target_revision,
       target_label.summary->>'name' AS target_name,
       coalesce(grimoria.catalog_entry_visible($1,$6,$7,chosen.release_id,chosen.entry_id,chosen.visibility),false)
           AS target_visible,
       EXISTS (
           SELECT FROM grimoria.builder_overrides o JOIN grimoria.builder_drafts d ON d.id=o.draft_id
           WHERE d.campaign_id=$1 AND d.character_id=$2
             AND (o.feat_release_id,o.feat_entry_id,o.feat_revision)=(old.release_id,old.entry_id,old.revision)
       ) AS has_waiver,
       dependencies.changes AS dependencies
FROM pinned old
CROSS JOIN LATERAL grimoria.catalog_localized_entry(old.release_id,old.entry_id,$3) label
LEFT JOIN candidates same ON same.entry_id=old.entry_id
LEFT JOIN LATERAL (
    SELECT min(c.entry_id) AS entry_id, count(*)
    FROM candidates c
    JOIN grimoria.catalog_relations rel ON rel.release_id=c.release_id AND rel.entry_id=c.entry_id
    JOIN grimoria.catalog_releases anchor ON anchor.id=rel.target_release_id
    JOIN grimoria.catalog_releases destination ON destination.id=c.release_id
    WHERE rel.kind='revisionOf' AND rel.target_entry_id=old.entry_id AND anchor.pack_key=destination.pack_key
) successor ON true
LEFT JOIN candidates chosen ON chosen.entry_id=CASE
    WHEN same.entry_id IS NOT NULL AND (old.fingerprint,old.source_name) IS DISTINCT FROM (same.fingerprint,same.source_name)
        THEN same.entry_id
    WHEN successor.count=1 THEN successor.entry_id
    ELSE same.entry_id END
LEFT JOIN LATERAL grimoria.catalog_localized_entry(chosen.release_id,chosen.entry_id,$3) target_label ON true
LEFT JOIN LATERAL (
    WITH versions AS (
        SELECT e.release_id, e.entry_id, rel.kind, target.entry_id AS target_id,
               target.fingerprint, target.source_name,
               jsonb_build_object('packId',target.pack_id,'packVersion',target.version,
                                  'entryId',target.entry_id,'revision',target.revision) AS reference,
               t.summary->>'name' AS name
        FROM grimoria.catalog_relations rel
        JOIN (VALUES (old.release_id,old.entry_id),(chosen.release_id,chosen.entry_id)) e(release_id,entry_id)
          USING (release_id,entry_id)
        JOIN grimoria.catalog_entry_details target
          ON target.release_id=rel.target_release_id AND target.entry_id=rel.target_entry_id
        CROSS JOIN LATERAL grimoria.catalog_localized_entry(target.release_id,target.entry_id,$3) t
        WHERE rel.kind NOT IN ('references','revisionOf','variantOf','equivalentTo') AND rel.kind NOT LIKE '/references/%'
    ), previous AS (
        SELECT * FROM versions WHERE release_id=old.release_id AND entry_id=old.entry_id
    ), next AS (
        SELECT * FROM versions WHERE release_id=chosen.release_id AND entry_id=chosen.entry_id
    ), changes AS (
        SELECT DISTINCT p.reference AS from_ref, n.reference AS to_ref, p.name AS from_name, n.name AS to_name
        FROM previous p FULL JOIN next n USING (kind,target_id)
        WHERE (p.reference,p.fingerprint,p.source_name) IS DISTINCT FROM (n.reference,n.fingerprint,n.source_name)
    )
    SELECT coalesce(jsonb_agg(jsonb_build_object('from',from_ref,'to',to_ref,
                                               'fromName',from_name,'toName',to_name)
                              ORDER BY from_ref,to_ref),'[]'::jsonb) AS changes
    FROM changes WHERE chosen.entry_id IS NOT NULL
) dependencies ON true
ORDER BY old.entry_id,old.revision
