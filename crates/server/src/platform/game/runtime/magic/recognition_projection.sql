SELECT opened.after_state->>'rollId', CASE
  WHEN $2 THEN jsonb_build_object('canResolve', resolved.id IS NULL AND t.status='answered'
        AND COALESCE(opened.session_id=$8,false)
        AND EXISTS (SELECT FROM grimoria.memberships m JOIN grimoria.accounts a ON a.id=m.account_id
            JOIN grimoria.characters c ON (c.campaign_id,c.id,c.account_id)=(t.campaign_id,t.character_id,t.account_id)
            WHERE (m.campaign_id,m.account_id,m.joined_at)=(t.campaign_id,t.account_id,t.joined_at)
              AND m.revoked_at IS NULL AND m.role='player' AND NOT a.suspended AND c.status='active'),
        'success',resolved.after_state->'success')
  WHEN spell.entry_id IS NOT NULL THEN
    jsonb_build_object('spellName', localized.summary->>'name','spell',resolved.after_state->'spell')
  ELSE NULL
END
FROM grimoria.game_events opened
JOIN grimoria.narrative_roll_targets t ON (t.campaign_id,t.character_id,t.roll_id::text)=
  (opened.campaign_id,opened.character_id,opened.after_state->>'rollId')
LEFT JOIN grimoria.game_events resolved ON (resolved.campaign_id,resolved.session_id,resolved.character_id)=
  (opened.campaign_id,opened.session_id,opened.character_id)
  AND resolved.kind=$7 AND resolved.after_state->>'rollId'=opened.after_state->>'rollId'
LEFT JOIN grimoria.catalog_entry_details spell ON NOT $2 AND resolved.after_state->'success'='true'::jsonb
  AND (spell.pack_id,spell.version,spell.entry_id,spell.revision)=
    (resolved.after_state#>>'{spell,packId}',resolved.after_state#>>'{spell,packVersion}',
     resolved.after_state#>>'{spell,entryId}',(resolved.after_state#>>'{spell,revision}')::integer)
  AND grimoria.catalog_entry_visible($1,$3,false,spell.release_id,spell.entry_id,spell.visibility)
  AND (
    EXISTS (SELECT FROM grimoria.campaign_catalog_entries q WHERE q.campaign_id=$1
       AND (q.release_id,q.entry_id)=(spell.release_id,spell.entry_id))
    OR EXISTS (SELECT FROM grimoria.catalog_references f JOIN grimoria.catalog_releases r ON r.id=f.release_id
       WHERE f.campaign_id=$1 AND f.account_id=$3 AND (f.release_id,f.entry_id)=(spell.release_id,spell.entry_id)
         AND (r.campaign_id IS NULL OR r.campaign_id=$1))
  )
  AND NOT EXISTS (SELECT FROM grimoria.campaign_catalog_entries q WHERE q.campaign_id=$1 AND q.entry_id=spell.entry_id
      AND NOT grimoria.catalog_entry_visible($1,$3,false,q.release_id,q.entry_id,q.visibility))
LEFT JOIN LATERAL grimoria.catalog_localized_entry(spell.release_id,spell.entry_id,
    COALESCE((SELECT language FROM grimoria.catalog_language_preferences WHERE account_id=$3),'it')) localized
  ON spell.release_id IS NOT NULL
WHERE opened.campaign_id=$1 AND opened.kind=$6 AND opened.after_state->>'rollId'=ANY($5)
  AND ($2 OR (t.account_id=$3 AND t.joined_at=$4))
