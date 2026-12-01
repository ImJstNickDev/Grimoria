CREATE TABLE grimoria.campaign_catalog_locks (
    campaign_id uuid PRIMARY KEY REFERENCES grimoria.campaigns(id) ON DELETE CASCADE,
    ruleset text NOT NULL CHECK (ruleset = '2024')
);

CREATE TABLE grimoria.campaign_catalog_packs (
    campaign_id uuid NOT NULL REFERENCES grimoria.campaign_catalog_locks(campaign_id) ON DELETE CASCADE,
    pack_id text NOT NULL,
    release_id uuid NOT NULL,
    PRIMARY KEY (campaign_id, pack_id),
    FOREIGN KEY (release_id, pack_id) REFERENCES grimoria.catalog_releases(id, pack_id)
);

CREATE TABLE grimoria.catalog_language_preferences (
    account_id uuid PRIMARY KEY REFERENCES grimoria.accounts(id) ON DELETE CASCADE,
    language text NOT NULL CHECK (language IN ('en', 'it'))
);

-- A consumer, such as a future character sheet, owns the exact release and
-- revision it selected. Only its recipient and the campaign DMs can resolve it.
CREATE TABLE grimoria.catalog_references (
    id uuid PRIMARY KEY,
    campaign_id uuid NOT NULL,
    account_id uuid NOT NULL,
    consumer text NOT NULL CHECK (btrim(consumer) <> ''),
    release_id uuid NOT NULL,
    entry_id text NOT NULL,
    revision integer NOT NULL,
    FOREIGN KEY (campaign_id, account_id) REFERENCES grimoria.memberships(campaign_id, account_id) ON DELETE CASCADE,
    FOREIGN KEY (release_id, entry_id, revision) REFERENCES grimoria.catalog_entries(release_id, entry_id, revision)
);
CREATE INDEX catalog_references_lookup ON grimoria.catalog_references(campaign_id,entry_id,release_id);

CREATE VIEW grimoria.catalog_entry_details AS
SELECT e.release_id, e.entry_id, e.source_id, e.kind, e.revision, e.visibility, e.entry, e.fingerprint,
       s.name AS source_name, s.edition, s.family, r.pack_id, r.version
FROM grimoria.catalog_entries e
JOIN grimoria.catalog_sources s USING (release_id,source_id)
JOIN grimoria.catalog_releases r ON r.id=e.release_id;

-- Select editions per source even if both PHBs are bundled in the same release.
CREATE FUNCTION grimoria.catalog_selection_entries(selection uuid[])
RETURNS SETOF grimoria.catalog_entry_details LANGUAGE sql STABLE AS $$
    SELECT e.* FROM grimoria.catalog_entry_details e
    WHERE e.release_id=ANY(selection)
      AND NOT (e.family='phb' AND e.edition='2014' AND EXISTS (
          SELECT FROM grimoria.catalog_sources s WHERE s.release_id=ANY(selection)
              AND s.family='phb' AND s.edition='2024'
      ))
$$;

CREATE VIEW grimoria.campaign_catalog_entries AS
SELECT locks.campaign_id, e.* FROM (
    SELECT p.campaign_id, array_agg(p.release_id) AS releases
    FROM grimoria.campaign_catalog_packs p JOIN grimoria.catalog_releases r ON r.id=p.release_id
    WHERE r.campaign_id IS NULL OR r.campaign_id=p.campaign_id
    GROUP BY p.campaign_id
) locks CROSS JOIN LATERAL grimoria.catalog_selection_entries(locks.releases) e;

-- All translations contribute to the index regardless of the reader's language.
CREATE FUNCTION grimoria.catalog_search_words(name text, aliases text[])
RETURNS tsvector LANGUAGE sql IMMUTABLE PARALLEL SAFE AS $$
    SELECT to_tsvector('pg_catalog.simple', name || ' ' || coalesce(array_to_string(aliases,' '),''))
$$;
CREATE INDEX catalog_translation_words ON grimoria.catalog_translations
USING gin (grimoria.catalog_search_words(name,aliases));

CREATE INDEX catalog_source_words ON grimoria.catalog_sources
USING gin (to_tsvector('pg_catalog.simple',source_id || ' ' || name));
CREATE INDEX catalog_category_words ON grimoria.catalog_entries
USING gin (to_tsvector('pg_catalog.simple',kind));

CREATE FUNCTION grimoria.catalog_localized_entry(release uuid, identity text, preferred text)
RETURNS TABLE (summary jsonb, description text) LANGUAGE sql STABLE AS $$
    SELECT jsonb_build_object(
        'id', e.entry_id, 'kind', e.kind, 'source', e.source_id,
        'sourceName', e.source_name, 'edition', e.edition, 'family', e.family,
        'packId', e.pack_id, 'version', e.version, 'releaseId', e.release_id,
        'revision', e.revision, 'language', t.language, 'name', t.name
    ), t.description
    FROM grimoria.catalog_entry_details e
    JOIN grimoria.catalog_translations t USING(release_id,entry_id)
    WHERE e.release_id=$1 AND e.entry_id=$2 AND (split_part(t.language,'-',1)=$3 OR t.language='en')
    ORDER BY (t.language=$3) DESC, (split_part(t.language,'-',1)=$3) DESC, t.language
    LIMIT 1
$$;
