-- Existing guided sheets already record the acquired feature and the calculated
-- Charisma modifier. Start tracking the pool only when both are available.
WITH qualified_sources(pack_id, entry_id) AS (
    VALUES
        ('official.phb-2014', 'feature.phb-2014.classfeature-bard-phb-1-bardic-inspiration'),
        ('official.phb-2024', 'feature.phb-2024.classfeature-bard-xphb-1-bardic-inspiration')
),
missing_pools AS (
    SELECT sheet.character_id, pin.entry_id, source.reference,
           GREATEST(1, charisma.modifier)::integer AS maximum
    FROM grimoria.character_sheets AS sheet
    JOIN grimoria.catalog_references AS pin ON pin.character_id = sheet.character_id
    JOIN grimoria.catalog_releases AS release ON release.id = pin.release_id
    JOIN qualified_sources AS rule ON rule.entry_id = pin.entry_id AND rule.pack_id = release.pack_id
    CROSS JOIN LATERAL (
        SELECT jsonb_build_object(
            'entryId', pin.entry_id, 'packId', release.pack_id,
            'packVersion', release.version, 'revision', pin.revision
        ) AS reference
    ) AS source
    CROSS JOIN LATERAL (
        SELECT CASE WHEN jsonb_typeof(value) = 'number' THEN value::numeric END AS modifier
        FROM (SELECT sheet.evaluation #> '{stats,values,ability.cha.modifier,value}' AS value) AS stat
    ) AS charisma
    WHERE sheet.mode = 'guided' AND release.campaign_id IS NULL
      AND release.version = '1.3.0' AND pin.revision = 3
      AND charisma.modifier BETWEEN -2147483648 AND 2147483647
      AND charisma.modifier = trunc(charisma.modifier)
      AND sheet.evaluation->'grants' @> jsonb_build_array(
          jsonb_build_object('benefit', jsonb_build_object('kind', 'entry', 'entry', source.reference))
      )
      AND jsonb_typeof(sheet.state->'resources') = 'array'
      AND NOT sheet.state->'resources' @> jsonb_build_array(jsonb_build_object('key', pin.entry_id))
),
additions AS (
    SELECT character_id, jsonb_agg(jsonb_build_object(
        'id', gen_random_uuid(), 'key', entry_id, 'kind', 'custom', 'name', 'Ispirazione Bardica',
        'current', maximum, 'maximum', maximum, 'reference', reference
    ) ORDER BY entry_id) AS pools
    FROM missing_pools
    GROUP BY character_id
)
UPDATE grimoria.character_sheets AS sheet
SET state = jsonb_set(sheet.state, '{resources}', sheet.state->'resources' || additions.pools)
FROM additions
WHERE sheet.character_id = additions.character_id;
