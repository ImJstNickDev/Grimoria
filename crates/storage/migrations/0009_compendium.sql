-- A pack name belongs to an instance or one campaign. A scoped foreign key keeps
-- each release in the namespace assigned by the server at publication.
CREATE TABLE grimoria.catalog_packs (
    id uuid PRIMARY KEY,
    pack_id text NOT NULL,
    campaign_id uuid REFERENCES grimoria.campaigns(id),
    scope text GENERATED ALWAYS AS (COALESCE(campaign_id::text, 'instance')) STORED,
    UNIQUE (scope, pack_id),
    UNIQUE (id, scope, pack_id)
);

CREATE TABLE grimoria.catalog_releases (
    id uuid PRIMARY KEY,
    pack_key uuid NOT NULL,
    pack_id text NOT NULL,
    version text NOT NULL,
    name text NOT NULL,
    campaign_id uuid REFERENCES grimoria.campaigns(id),
    scope text GENERATED ALWAYS AS (COALESCE(campaign_id::text, 'instance')) STORED,
    manifest jsonb NOT NULL,
    digest text NOT NULL CHECK (digest ~ '^[0-9a-f]{64}$'),
    installed_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    FOREIGN KEY (pack_key, scope, pack_id) REFERENCES grimoria.catalog_packs(id, scope, pack_id),
    UNIQUE (scope, pack_id, version),
    UNIQUE (id, pack_id),
    UNIQUE (id, pack_key)
);

CREATE TABLE grimoria.catalog_sources (
    release_id uuid NOT NULL REFERENCES grimoria.catalog_releases(id),
    source_id text NOT NULL,
    name text NOT NULL,
    edition text NOT NULL CHECK (edition IN ('2014', '2024', 'system')),
    family text NOT NULL,
    PRIMARY KEY (release_id, source_id)
);

-- Releases may reuse an unchanged revision. Its fingerprint includes resolved
-- target revisions as well as mechanics, translations, provenance and visibility.
CREATE TABLE grimoria.catalog_revisions (
    pack_key uuid NOT NULL REFERENCES grimoria.catalog_packs(id),
    entry_id text NOT NULL,
    revision integer NOT NULL CHECK (revision > 0),
    fingerprint text NOT NULL,
    PRIMARY KEY (pack_key, entry_id, revision),
    UNIQUE (pack_key, entry_id, revision, fingerprint)
);

CREATE TABLE grimoria.catalog_entries (
    release_id uuid NOT NULL,
    pack_key uuid NOT NULL,
    entry_id text NOT NULL,
    source_id text NOT NULL,
    kind text NOT NULL,
    revision integer NOT NULL,
    fingerprint text NOT NULL,
    visibility text NOT NULL CHECK (visibility IN ('public', 'dm')),
    entry jsonb NOT NULL,
    PRIMARY KEY (release_id, entry_id),
    UNIQUE (release_id, entry_id, revision),
    FOREIGN KEY (release_id, pack_key) REFERENCES grimoria.catalog_releases(id, pack_key),
    FOREIGN KEY (release_id, source_id) REFERENCES grimoria.catalog_sources(release_id, source_id),
    FOREIGN KEY (pack_key, entry_id, revision, fingerprint)
        REFERENCES grimoria.catalog_revisions(pack_key, entry_id, revision, fingerprint)
);

CREATE INDEX catalog_entries_by_identity ON grimoria.catalog_entries(entry_id,revision);
CREATE INDEX catalog_sources_by_identity ON grimoria.catalog_sources(source_id);

CREATE TABLE grimoria.catalog_translations (
    release_id uuid NOT NULL,
    entry_id text NOT NULL,
    language text NOT NULL,
    name text NOT NULL,
    description text NOT NULL,
    aliases text[] NOT NULL,
    PRIMARY KEY (release_id, entry_id, language),
    FOREIGN KEY (release_id, entry_id) REFERENCES grimoria.catalog_entries(release_id, entry_id)
);

CREATE TABLE grimoria.catalog_dependencies (
    release_id uuid NOT NULL REFERENCES grimoria.catalog_releases(id),
    dependency_release_id uuid NOT NULL REFERENCES grimoria.catalog_releases(id),
    CHECK (release_id <> dependency_release_id),
    PRIMARY KEY (release_id, dependency_release_id)
);

CREATE TABLE grimoria.catalog_relations (
    release_id uuid NOT NULL,
    entry_id text NOT NULL,
    kind text NOT NULL,
    target_release_id uuid NOT NULL,
    target_entry_id text NOT NULL,
    PRIMARY KEY (release_id, entry_id, kind, target_entry_id),
    FOREIGN KEY (release_id, entry_id) REFERENCES grimoria.catalog_entries(release_id, entry_id),
    FOREIGN KEY (target_release_id, target_entry_id)
        REFERENCES grimoria.catalog_entries(release_id, entry_id)
);

CREATE TABLE grimoria.catalog_assets (
    release_id uuid NOT NULL REFERENCES grimoria.catalog_releases(id),
    path text NOT NULL,
    sha256 text NOT NULL,
    content bytea NOT NULL,
    PRIMARY KEY (release_id, path),
    CHECK (sha256 = encode(sha256(content), 'hex'))
);
