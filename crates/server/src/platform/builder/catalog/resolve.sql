WITH RECURSIVE visible AS MATERIALIZED (
    SELECT release_id, entry_id, pack_id, version, revision, kind
    FROM grimoria.catalog_visible_entries($1,$2,$3)
), sheet_pins AS MATERIALIZED (
    SELECT f.release_id, f.entry_id, f.revision, e.visibility, r.pack_id, r.version,
           e.operational AS operational
    FROM grimoria.catalog_references f
    JOIN grimoria.catalog_entries e USING(release_id,entry_id,revision)
    JOIN grimoria.catalog_releases r ON r.id=f.release_id
    WHERE f.character_id=$4 AND f.campaign_id=$1 AND ($3 OR f.account_id=$2)
      AND (r.campaign_id IS NULL OR r.campaign_id=$1)
), campaign_conflict AS (
    SELECT e.entry_id FROM grimoria.campaign_catalog_entries e
    WHERE e.campaign_id=$1 AND NOT EXISTS (
        SELECT FROM visible v WHERE (v.release_id,v.entry_id)=(e.release_id,e.entry_id)
    )
), available AS MATERIALIZED (
    SELECT v.* FROM visible v
    -- An unreadable historical pin still binds this sheet's exact identity.
    -- A different visible release cannot substitute for it within this sheet.
    WHERE NOT EXISTS (
        SELECT FROM sheet_pins f
        WHERE (f.pack_id,f.version,f.entry_id,f.revision)=(v.pack_id,v.version,v.entry_id,v.revision)
          AND f.release_id<>v.release_id
    )
), requested AS (
    SELECT "packId", "packVersion", "entryId", revision
    FROM jsonb_to_recordset($6) AS refs("packId" text,"packVersion" text,"entryId" text,revision integer)
), roots AS (
    SELECT v.release_id, v.entry_id, true AS selectable FROM available v
    WHERE v.kind=ANY($5::text[]) OR (v.pack_id,v.version,v.entry_id,v.revision) IN (SELECT * FROM requested)
    UNION
    SELECT f.release_id, f.entry_id, v.release_id IS NOT NULL
    FROM sheet_pins f LEFT JOIN available v USING(release_id,entry_id)
    WHERE NOT f.operational
      AND grimoria.catalog_entry_visible($1,$2,$3,f.release_id,f.entry_id,f.visibility)
      -- A public historical version cannot bypass an active restriction.
      AND NOT EXISTS (
          SELECT FROM grimoria.campaign_catalog_entries current
          WHERE current.campaign_id=$1 AND current.entry_id=f.entry_id
            AND NOT EXISTS (SELECT FROM visible active
                            WHERE (active.release_id,active.entry_id)=(current.release_id,current.entry_id))
      )
), links_to_unselected AS MATERIALIZED (
    -- Only an authorized target outside the selectable roots can add to the
    -- closure. Filter links to roots before matching the mechanical paths.
    SELECT rel.release_id, rel.entry_id, rel.target_release_id, rel.target_entry_id, rel.kind
    FROM available target
    JOIN grimoria.catalog_relations rel
      ON (rel.target_release_id,rel.target_entry_id)=(target.release_id,target.entry_id)
    WHERE cardinality($5::text[])>0
      AND NOT EXISTS (
          SELECT FROM roots root
          WHERE (root.release_id,root.entry_id)=(target.release_id,target.entry_id)
            AND root.selectable
      )
), selected AS (
    SELECT release_id, entry_id, selectable FROM roots
    UNION
    -- Generic grants and prerequisites may use entries beyond the guided
    -- kinds. Follow exact active targets without hydrating unrelated lore.
    SELECT rel.target_release_id, rel.target_entry_id, true
    FROM selected s
    JOIN links_to_unselected rel USING(release_id,entry_id)
    WHERE rel.kind IN ('grants','prerequisite')
       OR rel.kind ~ '/(grants|prerequisites|modifiers|choices|multiclassGrants|multiclassPrerequisites|multiclassChoices|replacements|armorTraining)/'
), historical AS (
    SELECT release_id, entry_id FROM roots WHERE NOT selectable
    UNION
    -- A pinned class or trait still needs the exact mechanics of its own release.
    -- Resolve those dependencies for that sheet without adding them to the live catalog.
    SELECT rel.target_release_id, rel.target_entry_id
    FROM historical source
    JOIN grimoria.catalog_relations rel USING(release_id,entry_id)
    JOIN grimoria.catalog_entries target
      ON (target.release_id,target.entry_id)=(rel.target_release_id,rel.target_entry_id)
    JOIN grimoria.catalog_releases r ON r.id=target.release_id
    WHERE (rel.kind IN ('grants','prerequisite')
           OR rel.kind ~ '/(grants|prerequisites|modifiers|choices|multiclassGrants|multiclassPrerequisites|multiclassChoices|replacements|features|subclasses|resources|resource|spellcasting|armorTraining)/')
      AND (r.campaign_id IS NULL OR r.campaign_id=$1)
      AND NOT target.operational
      AND grimoria.catalog_entry_visible($1,$2,$3,target.release_id,target.entry_id,target.visibility)
      AND NOT EXISTS (
          SELECT FROM grimoria.campaign_catalog_entries current
          WHERE current.campaign_id=$1 AND current.entry_id=target.entry_id
            AND NOT EXISTS (SELECT FROM visible active
                            WHERE (active.release_id,active.entry_id)=(current.release_id,current.entry_id))
      )
), authorized_printings AS MATERIALIZED (
    -- This explicit pin bypasses edition precedence only. It never grants access
    -- to an unselected release or to a revision restricted for this recipient.
    SELECT e.release_id,e.entry_id FROM jsonb_to_recordset($8) AS pin("releaseId" uuid,
        "packId" text,"packVersion" text,"entryId" text,revision integer)
    JOIN grimoria.catalog_entry_details e
      ON (e.release_id,e.pack_id,e.version,e.entry_id,e.revision)=
         (pin."releaseId",pin."packId",pin."packVersion",pin."entryId",pin.revision)
    JOIN grimoria.campaign_catalog_packs p ON p.release_id=e.release_id AND p.campaign_id=$1
    JOIN grimoria.catalog_releases r ON r.id=e.release_id
    WHERE e.kind='feat' AND (e.edition IN ('2014','2024') OR r.homebrew)
      AND (r.campaign_id IS NULL OR r.campaign_id=$1)
      AND NOT e.operational
      AND grimoria.catalog_entry_visible($1,$2,false,e.release_id,e.entry_id,e.visibility)
      AND NOT EXISTS (SELECT FROM campaign_conflict WHERE entry_id=e.entry_id)
      AND NOT EXISTS (SELECT FROM sheet_pins f
          WHERE (f.pack_id,f.version,f.entry_id,f.revision)=(e.pack_id,e.version,e.entry_id,e.revision)
            AND f.release_id<>e.release_id)
), printing_dependencies AS (
    SELECT release_id,entry_id FROM authorized_printings
    UNION
    SELECT rel.target_release_id,rel.target_entry_id
    FROM printing_dependencies source JOIN grimoria.catalog_relations rel USING(release_id,entry_id)
    JOIN grimoria.catalog_entries target ON (target.release_id,target.entry_id)=(rel.target_release_id,rel.target_entry_id)
    JOIN grimoria.campaign_catalog_packs p ON p.release_id=target.release_id AND p.campaign_id=$1
    JOIN grimoria.catalog_releases r ON r.id=target.release_id
    WHERE (rel.kind IN ('grants','prerequisite','equivalentTo')
           OR rel.kind ~ '/(grants|prerequisites|modifiers|choices|spellcasting)/')
      AND (r.campaign_id IS NULL OR r.campaign_id=$1)
      AND NOT target.operational
      AND grimoria.catalog_entry_visible($1,$2,false,target.release_id,target.entry_id,target.visibility)
      AND NOT EXISTS (SELECT FROM campaign_conflict WHERE entry_id=target.entry_id)
      AND NOT EXISTS (SELECT FROM sheet_pins f
          WHERE (f.pack_id,f.version,f.entry_id,f.revision)=(r.pack_id,r.version,target.entry_id,target.revision)
            AND f.release_id<>target.release_id)
), restricted_mechanics AS (
    SELECT * FROM historical UNION SELECT * FROM printing_dependencies
), ordinary_resolved AS (
    SELECT * FROM selected
    UNION ALL
    SELECT h.release_id, h.entry_id, false
    FROM restricted_mechanics h
    WHERE NOT EXISTS (
        SELECT FROM selected s WHERE (s.release_id,s.entry_id)=(h.release_id,h.entry_id)
    )
), operational_providers AS MATERIALIZED (
    SELECT e.release_id,e.entry_id FROM grimoria.catalog_entries e
    JOIN grimoria.catalog_releases r ON r.id=e.release_id
    WHERE e.operational
      AND (r.campaign_id IS NULL OR r.campaign_id=$1)
), grant_edges AS MATERIALIZED (
    SELECT r.release_id,r.entry_id,r.kind AS grant_path,r.target_release_id,r.target_entry_id
    FROM operational_providers provider JOIN grimoria.catalog_relations r
      ON (provider.release_id,provider.entry_id)=(r.target_release_id,r.target_entry_id)
    WHERE r.kind='grants' OR r.kind ~ '/grants/[0-9]+/entry/target$'
    UNION
    SELECT r.release_id,r.entry_id,r.kind AS grant_path,r.target_release_id,r.target_entry_id
    FROM operational_providers provider JOIN grimoria.catalog_relations r USING(release_id,entry_id)
    WHERE r.kind='grants' OR r.kind ~ '/grants/[0-9]+/entry/target$'
), approved_edges AS MATERIALIZED (
    SELECT edge.*, e.visibility, e.revision, r.pack_id, r.version
    FROM grant_edges edge JOIN grimoria.catalog_entries e
      ON (e.release_id,e.entry_id)=(edge.target_release_id,edge.target_entry_id)
    JOIN grimoria.catalog_releases r ON r.id=e.release_id
    WHERE NOT EXISTS (SELECT FROM sheet_pins f
        WHERE (f.pack_id,f.version,f.entry_id,f.revision)=(r.pack_id,r.version,e.entry_id,e.revision)
          AND f.release_id<>e.release_id)
), operation_context(release_id,entry_id,historical) AS (
    SELECT b.release_id,b.entry_id,NOT b.selectable AND EXISTS (SELECT FROM historical h
        WHERE (h.release_id,h.entry_id)=(b.release_id,b.entry_id))
    FROM ordinary_resolved b
    WHERE EXISTS (SELECT FROM approved_edges a WHERE (a.release_id,a.entry_id)=(b.release_id,b.entry_id))
    UNION
    SELECT a.target_release_id,a.target_entry_id,o.historical
    FROM operation_context o JOIN approved_edges a USING(release_id,entry_id)
    WHERE grimoria.catalog_operational_grant_visible($1,$2,$3,$4,a.release_id,a.entry_id,a.grant_path,
          a.target_release_id,a.target_entry_id,a.visibility,o.historical)
), authorized_grants AS MATERIALIZED (
    SELECT a.release_id,a.entry_id,a.grant_path,a.target_entry_id,
           jsonb_build_object('entryId',a.target_entry_id,'packId',a.pack_id,
                              'packVersion',a.version,'revision',a.revision) AS ref,
           grimoria.catalog_dependency_visible($1,$2,$3,a.target_release_id,a.target_entry_id,a.visibility,o.historical) AS ordinary
    FROM (SELECT DISTINCT release_id,entry_id,historical FROM operation_context) o
    JOIN approved_edges a USING(release_id,entry_id)
    WHERE grimoria.catalog_operational_grant_visible($1,$2,$3,$4,a.release_id,a.entry_id,a.grant_path,
          a.target_release_id,a.target_entry_id,a.visibility,o.historical)
), qualified_by_path AS (
    SELECT release_id,entry_id,grant_path,jsonb_object_agg(target_entry_id,ref) AS targets
    FROM authorized_grants GROUP BY release_id,entry_id,grant_path
), operational_bindings AS (
    SELECT release_id,entry_id,jsonb_object_agg(grant_path,targets) AS grants
    FROM qualified_by_path GROUP BY release_id,entry_id
), ordinary_bindings AS (
    -- Older templates may resolve grants from expanded choice data without a
    -- source pointer. A scoped disclosure must never enter that fallback.
    SELECT release_id,entry_id,jsonb_object_agg(target_entry_id,ref) AS grants
    FROM authorized_grants WHERE ordinary GROUP BY release_id,entry_id
), resolved AS (
    SELECT * FROM ordinary_resolved
    UNION ALL
    SELECT DISTINCT o.release_id,o.entry_id,false FROM operation_context o
    WHERE NOT EXISTS (SELECT FROM ordinary_resolved s WHERE (s.release_id,s.entry_id)=(o.release_id,o.entry_id))
), dependency_tree(root, dependency) AS (
    SELECT s.release_id, d.dependency_release_id
    FROM (SELECT DISTINCT release_id FROM resolved) s
    JOIN grimoria.catalog_dependencies d USING(release_id)
    UNION
    SELECT t.root, d.dependency_release_id FROM dependency_tree t
    JOIN grimoria.catalog_dependencies d ON d.release_id=t.dependency
), dependencies AS (
    SELECT t.root, jsonb_object_agg(r.pack_id,r.version) AS versions
    FROM dependency_tree t
    JOIN grimoria.catalog_releases r ON r.id=t.dependency
    WHERE r.campaign_id IS NULL OR r.campaign_id=$1
    GROUP BY t.root
), preferred AS (
    SELECT coalesce((
        SELECT language FROM grimoria.catalog_language_preferences WHERE account_id=$2
    ), 'it') AS language
)
SELECT e.release_id, e.pack_id, e.version, e.entry_id, e.revision, e.kind, l.name,
       e.source_id, e.source_name, e.edition, e.family,
       r.homebrew,
       EXISTS (SELECT FROM sheet_pins f WHERE (f.release_id,f.entry_id)=(s.release_id,s.entry_id)) AS sheet_pin,
       EXISTS (SELECT FROM authorized_printings p WHERE (p.release_id,p.entry_id)=(s.release_id,s.entry_id)) AS printing_authorized,
       CASE
           WHEN jsonb_typeof(mechanical.data#>'{cost,amount}')='number'
               THEN jsonb_set(mechanical.data,'{cost,amount}',to_jsonb(mechanical.data#>>'{cost,amount}'))
           WHEN jsonb_typeof(mechanical.data#>'{exchange,amount}')='number'
               THEN jsonb_set(mechanical.data,'{exchange,amount}',to_jsonb(mechanical.data#>>'{exchange,amount}'))
           ELSE mechanical.data
       END AS data, s.selectable,
       e.operational AS operational_provider,
       coalesce(ordinary.grants,'{}'::jsonb) AS operational_grants,
       coalesce(binding.grants,'{}'::jsonb) AS qualified_grants,
       EXISTS (SELECT FROM operation_context o WHERE (o.release_id,o.entry_id)=(s.release_id,s.entry_id)
               AND NOT o.historical) AS current_grant_context,
       CASE WHEN e.kind='lineage' THEN e.entry ? 'thumbnail' AND (
           NOT (e.entry ? 'thumbnailSource') OR EXISTS (
               SELECT FROM visible original
               WHERE original.release_id=e.release_id
                 AND original.entry_id=e.entry->>'thumbnailSource'
           )
       ) ELSE false END AS thumbnail,
       coalesce(d.versions,'{}'::jsonb) AS dependencies,
       to_jsonb(ARRAY(
           SELECT jsonb_build_object('kind',rel.kind,'target',rel.target_entry_id)
           FROM grimoria.catalog_relations rel
           WHERE (rel.release_id,rel.entry_id)=(s.release_id,s.entry_id) AND left(rel.kind,1)<>'/'
           -- Keep mandatory prerequisites and grants intact. The engine can
           -- resolve their targets only against the authorized catalog.
           ORDER BY rel.kind,rel.target_entry_id
       )) AS relations,
       (SELECT CASE WHEN $7 THEN grimoria.builder_catalog_fingerprint($1,$2) END) AS fingerprint
FROM resolved s
JOIN grimoria.catalog_entry_details e USING(release_id,entry_id)
JOIN grimoria.catalog_releases r ON r.id=s.release_id
LEFT JOIN dependencies d ON d.root=s.release_id
LEFT JOIN operational_bindings binding USING(release_id,entry_id)
LEFT JOIN ordinary_bindings ordinary USING(release_id,entry_id)
-- Preserve the subquery so the mechanical projection reads the full
-- stored entry only once before normalizing numeric costs and exchange rates.
CROSS JOIN LATERAL (SELECT e.entry->'data' AS data OFFSET 0) mechanical
CROSS JOIN preferred
CROSS JOIN LATERAL (
    SELECT t.name FROM grimoria.catalog_translations t
    WHERE (t.release_id,t.entry_id)=(e.release_id,e.entry_id)
      AND (split_part(t.language,'-',1)=preferred.language OR t.language='en')
    ORDER BY (t.language=preferred.language) DESC,
             (split_part(t.language,'-',1)=preferred.language) DESC, t.language
    LIMIT 1
) l
