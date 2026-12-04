-- Old releases may predate the reserved namespace. Resolve by release ID
-- whenever persisted provenance is available. Pins retained only for history
-- do not keep the campaign suspended.
WITH suspect AS MATERIALIZED (
    SELECT id, pack_id, version FROM grimoria.catalog_releases
    WHERE homebrew AND pack_id LIKE 'official.%'
      AND (campaign_id IS NULL OR campaign_id=$1)
), conflicts AS (
    SELECT 'selected' AS kind, r.id AS release_id,
           NULL::uuid AS character_id, NULL::uuid AS encounter_id
    FROM suspect r
    JOIN grimoria.campaign_catalog_packs p ON p.release_id=r.id AND p.campaign_id=$1
    UNION
    SELECT 'sheet', r.id, c.id, NULL::uuid
    FROM suspect r
    JOIN grimoria.catalog_references p ON p.release_id=r.id AND p.campaign_id=$1
    JOIN grimoria.characters c ON (c.campaign_id,c.id)=(p.campaign_id,p.character_id)
    JOIN grimoria.character_sheets s ON (s.campaign_id,s.character_id)=(c.campaign_id,c.id)
    WHERE c.status='active' AND jsonb_path_exists(
        jsonb_build_array(s.build-'historicalReferences',s.state,s.evaluation),
        '$.** ? (@.packId == $pack && @.packVersion == $version && @.entryId == $entry && @.revision == $revision)',
        jsonb_build_object('pack',r.pack_id,'version',r.version,'entry',p.entry_id,'revision',p.revision)
    )
    UNION
    SELECT 'inventory', r.id, c.id, NULL::uuid
    FROM suspect r
    JOIN grimoria.inventory_items i ON i.campaign_id=$1 AND i.quantity>0
    JOIN grimoria.characters c ON (c.campaign_id,c.id)=(i.campaign_id,i.character_id)
    WHERE c.status='active' AND (
        r.id::text IN (i.definition#>>'{mechanics,releaseId}',i.definition#>>'{mechanics,baseReleaseId}')
        OR (i.definition#>>'{mechanics,releaseId}' IS NULL
            AND (i.definition#>>'{reference,packId}',i.definition#>>'{reference,packVersion}')=(r.pack_id,r.version))
    )
    UNION
    SELECT 'encounter', r.id, NULL::uuid, e.id
    FROM suspect r
    JOIN grimoria.combat_encounters e ON e.campaign_id=$1 AND e.ended_at IS NULL
    WHERE jsonb_path_exists(
        e.state, '$.** ? (@.packId == $pack && @.packVersion == $version)',
        jsonb_build_object('pack',r.pack_id,'version',r.version)
    )
)
SELECT CASE WHEN NOT EXISTS (SELECT 1 FROM suspect) THEN '[]'::jsonb
       ELSE COALESCE((
           SELECT jsonb_agg(jsonb_strip_nulls(jsonb_build_object(
               'kind',kind,'releaseId',release_id,'characterId',character_id,
               'characterName',c.name,'encounterId',encounter_id
           )) ORDER BY kind,release_id,character_id,encounter_id)
           FROM conflicts r LEFT JOIN grimoria.characters c ON c.campaign_id=$1 AND c.id=r.character_id
       ),'[]'::jsonb) END
