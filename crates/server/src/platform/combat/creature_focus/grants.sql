-- The creature keeps its exact revision. The spell's edition may be filtered
-- from the catalog, but this operation still requires its release in the lock.
WITH provider AS (
    SELECT release_id, entry_id,
           entry #> ARRAY['data','statBlock','actionEconomy',$6::text] AS declaration,
           entry #> '{data,statBlock,actionEconomy,recharge}' AS recharge
    FROM grimoria.catalog_visible_entries($1,$2,true)
    WHERE (release_id,entry_id,revision)=($3,$4,$5) AND kind='creature'
      AND entry #>> '{data,statBlock,actionEconomy,version}'='1'
)
SELECT spell.entry_id AS spell_entry, spell.release_id AS spell_release,
       spell.pack_id AS spell_pack, spell.version AS spell_version, spell.revision AS spell_revision,
       localized.summary->>'name' AS spell_name, spell.edition, spell.entry->'data' AS data,
       source.entry_id AS source_entry, source.release_id AS source_release, source.revision AS source_revision
FROM provider p
JOIN grimoria.catalog_relations spell_link ON (spell_link.release_id,spell_link.entry_id)=(p.release_id,p.entry_id)
    AND spell_link.kind=format('/statBlock/actionEconomy/%s/spell/target',$6)
    AND spell_link.target_entry_id=p.declaration #>> '{spell,target}'
JOIN grimoria.catalog_entry_details spell
    ON (spell.release_id,spell.entry_id)=(spell_link.target_release_id,spell_link.target_entry_id)
JOIN grimoria.campaign_catalog_packs pack ON pack.campaign_id=$1 AND pack.release_id=spell.release_id
JOIN grimoria.catalog_releases installed ON installed.id=pack.release_id
    AND (installed.campaign_id IS NULL OR installed.campaign_id=$1)
LEFT JOIN grimoria.catalog_relations rule_link ON (rule_link.release_id,rule_link.entry_id)=(p.release_id,p.entry_id)
    AND rule_link.kind=format('/statBlock/actionEconomy/%s/rule/target',$6)
    AND rule_link.target_entry_id=p.declaration #>> '{rule,target}'
LEFT JOIN grimoria.catalog_visible_entries($1,$2,true) source
    ON (source.release_id,source.entry_id)=(rule_link.target_release_id,rule_link.target_entry_id)
    AND source.kind='rule'
CROSS JOIN LATERAL grimoria.catalog_localized_entry(spell.release_id,spell.entry_id,'it') localized
WHERE spell.kind='spell' AND spell.edition=$8 AND (
    NOT $7::boolean AND p.declaration->'rule' IS NULL AND EXISTS (
        SELECT FROM jsonb_array_elements(p.recharge) AS recharge(action)
        WHERE action->>'id'=$9 AND jsonb_typeof(action->'movingSphere')='object'
    )
    OR $7::boolean AND source.release_id IS NOT NULL AND EXISTS (
        SELECT FROM grimoria.catalog_relations link
        WHERE (link.release_id,link.entry_id)=(source.release_id,source.entry_id)
          AND link.kind='references'
          AND (link.target_release_id,link.target_entry_id)=(spell.release_id,spell.entry_id)
    )
)
