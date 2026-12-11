WITH acquired AS (
    SELECT e.release_id, e.entry_id, e.revision, e.pack_id, e.entry #> '{data,concentrationCheck}' AS policy
    FROM unnest($1::uuid[], $2::text[]) AS p(release_id, entry_id)
    JOIN grimoria.catalog_entry_details e USING (release_id, entry_id)
), source AS (
    SELECT s.release_id, s.entry_id, s.entry #>> '{data,school}' AS school
    FROM grimoria.character_concentrations c
    JOIN grimoria.catalog_entries s
      ON (s.release_id, s.entry_id, s.revision) = (c.release_id, c.entry_id, c.source_revision)
    WHERE (c.campaign_id, c.character_id, c.id) = ($3, $4, $5) AND c.ended_at IS NULL
), benefits AS (
    SELECT a.policy->>'benefit' AS benefit
    FROM acquired a CROSS JOIN source s
    WHERE a.policy->>'on' IN ('anySave', CASE WHEN $6 THEN 'damage' END)
      AND (a.policy->>'benefit' <> 'maintain' OR a.policy ?| ARRAY['school','spell'] OR a.policy @> '{"allSpells":true}'::jsonb)
      AND (NOT a.policy ? 'school' OR a.policy->>'school' = s.school)
      AND (NOT a.policy ? 'spell' OR EXISTS (
          SELECT FROM grimoria.catalog_relations r
          WHERE (r.release_id,r.entry_id,r.kind) = (a.release_id,a.entry_id,'/concentrationCheck/spell/target')
            AND (r.target_release_id,r.target_entry_id) = (s.release_id,s.entry_id)
      ))
    UNION ALL
    -- Exact legacy revisions predate the optional declarative policy.
    SELECT 'advantage' FROM acquired
    WHERE policy IS NULL AND revision = 1 AND (
        (pack_id, entry_id) IN (
            ('official.phb-2024','feat.phb-2024.war-caster'),
            ('official.phb-2024','option.phb-2024.eldritch-mind'),
            ('official.tasha','option.tasha.eldritch-mind')
        ) OR ($6 AND (pack_id,entry_id) = ('official.phb-2014','feat.phb-2014.war-caster'))
    )
)
SELECT EXISTS (SELECT FROM benefits WHERE benefit = 'maintain'),
       EXISTS (SELECT FROM benefits WHERE benefit = 'advantage')
