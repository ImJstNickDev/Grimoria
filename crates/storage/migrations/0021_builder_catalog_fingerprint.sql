-- Releases and their names, dependencies, and relations are immutable. Hash the
-- exact visible identities to detect changes to the lock, revelations, and era.
-- The language preference is included because it selects different names from
-- the same release. The mechanical closure can start from any visible entry.
CREATE FUNCTION grimoria.builder_catalog_fingerprint(campaign uuid, account uuid)
RETURNS bytea LANGUAGE sql STABLE AS $$
    SELECT sha256(convert_to(
        coalesce((SELECT language FROM grimoria.catalog_language_preferences WHERE account_id=$2),'it')
        || coalesce(string_agg(
            json_build_array(e.release_id,e.entry_id,e.revision,e.fingerprint)::text,
            E'\n' ORDER BY e.release_id,e.entry_id
        ), ''),
        'UTF8'
    ))
    FROM grimoria.catalog_visible_entries($1,$2,false) e
$$;
