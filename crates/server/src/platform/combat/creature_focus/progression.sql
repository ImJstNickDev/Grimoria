WITH acquired AS (
    SELECT feature.release_id, feature.entry_id, feature.entry#>'{data,concentrationCheck}' AS policy,
           feature.revision, feature.source_id, release.pack_id, release.version, release.digest,
           (release.campaign_id IS NULL AND NOT release.homebrew) AS instance_source
    FROM grimoria.catalog_entries progression
    CROSS JOIN LATERAL jsonb_array_elements(progression.entry#>'{data,levels}') WITH ORDINALITY AS lvl(value, idx)
    CROSS JOIN LATERAL jsonb_array_elements(lvl.value->'features') WITH ORDINALITY AS feature_ref(value, idx)
    JOIN grimoria.catalog_relations edge
      ON (edge.release_id,edge.entry_id,edge.kind) = ($1,$2,format('/levels/%s/features/%s/target',lvl.idx-1,feature_ref.idx-1))
    JOIN grimoria.catalog_entries feature ON (feature.release_id,feature.entry_id)=(edge.target_release_id,edge.target_entry_id)
    JOIN grimoria.catalog_releases release ON release.id=feature.release_id
    WHERE (progression.release_id,progression.entry_id,progression.revision)=($1,$2,$3)
      AND (lvl.value->>'level')::integer <= $4 AND progression.kind='class' AND feature.kind IN ('feature','trait')
), benefits AS (
    SELECT policy->>'benefit' AS benefit FROM acquired
    WHERE policy->>'version'='1'
      AND (policy->>'on'='anySave' AND policy->>'benefit'='advantage' OR policy->>'on'=$5)
      AND (
          policy->>'benefit' <> 'maintain' OR policy ?| ARRAY['school','spell'] OR policy @> '{"allSpells":true}'::jsonb
          OR (instance_source AND policy = '{"version":1,"on":"damage","benefit":"maintain"}'::jsonb
              AND (pack_id,source_id,entry_id)=($9::jsonb->>'pack',$9::jsonb->>'source',$9::jsonb->>'feature')
              AND ($9::jsonb->'releases') @> jsonb_build_array(jsonb_build_object('version',version,'revision',revision,'digest',digest)))
      )
      AND (NOT policy ? 'school' OR policy->>'school'=$6)
      AND (NOT policy ? 'spell' OR EXISTS (
          SELECT FROM grimoria.catalog_relations edge
          WHERE (edge.release_id,edge.entry_id,edge.kind)=(acquired.release_id,acquired.entry_id,'/concentrationCheck/spell/target')
            AND (edge.target_release_id,edge.target_entry_id)=($7,$8)
      ))
)
SELECT EXISTS(SELECT FROM benefits WHERE benefit='maintain' AND $5='damage'),
       EXISTS(SELECT FROM benefits WHERE benefit='advantage')
