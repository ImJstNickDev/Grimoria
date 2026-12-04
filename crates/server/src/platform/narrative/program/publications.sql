SELECT p.id,r.document_id,p.revision_id,p.session_id,p.created_at,coalesce(t.notice,p.notice) AS notice,
         CASE WHEN $4::bool THEN r.content ELSE r.content - 'markdown' - 'references' END AS content,
         t.delivered_at,t.read_at,t.revealed_at,t.pinned
     FROM grimoria.narrative_publications p
     JOIN grimoria.narrative_revisions r ON (r.campaign_id,r.id) = (p.campaign_id,p.revision_id)
     LEFT JOIN grimoria.narrative_visible_targets t ON
         (t.campaign_id,t.publication_id,t.account_id) = (p.campaign_id,p.id,$2)
     WHERE p.campaign_id = $1 AND ($3::bool OR t.account_id IS NOT NULL)
