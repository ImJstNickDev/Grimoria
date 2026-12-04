SELECT e.release_id,e.entry_id,r.target_release_id,r.target_entry_id,
    e.entry->'data'->(parts[1])->((parts[2])::integer) AS definition,
    sp.pack_id,sp.version,sp.revision,(sp.entry #>> '{data,level}')::integer AS base_level,local.summary->>'name' AS spell_name,
    cost.target_release_id AS cost_release,cost.target_entry_id AS cost_entry
FROM (SELECT DISTINCT * FROM unnest($1::uuid[],$2::text[]) p(release_id,entry_id)) p
JOIN grimoria.catalog_entry_details e USING(release_id,entry_id)
JOIN grimoria.catalog_relations r USING(release_id,entry_id)
CROSS JOIN LATERAL regexp_matches(r.kind,'^/(itemCasting|spellGrants)/([0-9]+)/target$') parts
JOIN grimoria.catalog_entry_details sp ON (sp.release_id,sp.entry_id)=(r.target_release_id,r.target_entry_id)
CROSS JOIN LATERAL grimoria.catalog_localized_entry(sp.release_id,sp.entry_id,
    COALESCE((SELECT language FROM grimoria.catalog_language_preferences WHERE account_id=$4),'it')) local
LEFT JOIN grimoria.catalog_relations cost ON (cost.release_id,cost.entry_id)=(e.release_id,e.entry_id)
    AND cost.kind='/'||parts[1]||'/'||parts[2]||'/resource/target'
WHERE grimoria.catalog_entry_visible($3,$4,$5,sp.release_id,sp.entry_id,sp.visibility)
AND NOT EXISTS (SELECT FROM grimoria.campaign_catalog_entries current WHERE current.campaign_id=$3 AND current.entry_id=sp.entry_id
    AND NOT grimoria.catalog_entry_visible($3,$4,$5,current.release_id,current.entry_id,current.visibility))
ORDER BY e.release_id,e.entry_id,r.kind
