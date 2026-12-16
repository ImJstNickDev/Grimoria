CREATE FUNCTION grimoria.catalog_entry_operational(entry jsonb)
RETURNS boolean LANGUAGE sql IMMUTABLE PARALLEL SAFE AS $$
    SELECT ($1->>'availability') IS NOT DISTINCT FROM 'operational'
$$;

ALTER TABLE grimoria.catalog_entries ADD COLUMN operational boolean NOT NULL DEFAULT false;

CREATE OR REPLACE VIEW grimoria.catalog_entry_details AS
SELECT e.release_id, e.entry_id, e.source_id, e.kind, e.revision, e.visibility, e.entry, e.fingerprint,
       s.name AS source_name, s.edition, s.family, r.pack_id, r.version, e.operational
FROM grimoria.catalog_entries e
JOIN grimoria.catalog_sources s USING (release_id,source_id)
JOIN grimoria.catalog_releases r ON r.id=e.release_id;

-- Call only after proving how this exact entry is reached by the domain action
-- or secured character state. A release in the lock is necessary for new use.
CREATE FUNCTION grimoria.catalog_dependency_visible(
    campaign uuid, account uuid, is_dm boolean, release uuid, entry text,
    visibility text, allow_historical boolean
) RETURNS boolean LANGUAGE sql STABLE AS $$
    SELECT EXISTS (SELECT FROM grimoria.catalog_releases r
                   WHERE r.id=$4 AND (r.campaign_id IS NULL OR r.campaign_id=$1))
       AND ($7 OR EXISTS (SELECT FROM grimoria.campaign_catalog_packs p
                         WHERE p.campaign_id=$1 AND p.release_id=$4))
       AND grimoria.catalog_entry_visible($1,$2,$3,$4,$5,$6)
       AND NOT EXISTS (
           SELECT FROM grimoria.campaign_catalog_packs p
           JOIN grimoria.catalog_entries active ON active.release_id=p.release_id AND active.entry_id=$5
           WHERE p.campaign_id=$1
             AND NOT grimoria.catalog_entry_visible($1,$2,$3,active.release_id,active.entry_id,active.visibility)
       )
$$;

CREATE INDEX catalog_operational_entries ON grimoria.catalog_entries(release_id,entry_id) WHERE operational;

CREATE INDEX catalog_grants_by_target ON grimoria.catalog_relations(target_release_id,target_entry_id)
WHERE kind='grants' OR kind ~ '/grants/[0-9]+/entry/target$';

-- Entries marked as operational are reachable through exact domain references.
-- They are not candidates in the ordinary campaign catalog or its pickers.
CREATE OR REPLACE FUNCTION grimoria.catalog_selection_entries(selection uuid[])
RETURNS SETOF grimoria.catalog_entry_details LANGUAGE sql STABLE AS $$
    SELECT e.* FROM grimoria.catalog_entry_details e
    WHERE e.release_id=ANY(selection)
      AND NOT e.operational
      AND NOT (e.family='phb' AND e.edition='2014' AND EXISTS (
          SELECT FROM grimoria.catalog_sources s WHERE s.release_id=ANY(selection)
              AND s.family='phb' AND s.edition='2024'
      ))
$$;

-- Operational entries never enter the picker fingerprint through its ordinary
-- rows. Its evaluator also depends on the exact lock and live revelations.
CREATE OR REPLACE FUNCTION grimoria.builder_catalog_fingerprint(campaign uuid, account uuid)
RETURNS bytea LANGUAGE sql STABLE AS $$
    SELECT sha256(convert_to(jsonb_build_array(
        coalesce((SELECT language FROM grimoria.catalog_language_preferences WHERE account_id=$2),'it'),
        (SELECT array_agg(p.release_id ORDER BY p.release_id)
         FROM grimoria.campaign_catalog_packs p WHERE p.campaign_id=$1),
        (SELECT jsonb_agg(jsonb_build_array(r.release_id,r.entry_id) ORDER BY r.release_id,r.entry_id)
         FROM grimoria.catalog_revealed_entries($1,$2) r)
    )::text || E'\n' || coalesce(string_agg(
        json_build_array(e.release_id,e.entry_id,e.revision,e.fingerprint)::text,
        E'\n' ORDER BY e.release_id,e.entry_id
    ),''),'UTF8'))
    FROM grimoria.catalog_visible_entries($1,$2,false) e
$$;
