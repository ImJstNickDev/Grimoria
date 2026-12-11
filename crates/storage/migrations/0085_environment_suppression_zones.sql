CREATE TABLE grimoria.environment_suppression_zones (
    id uuid PRIMARY KEY,
    campaign_id uuid NOT NULL REFERENCES grimoria.campaigns(id) ON DELETE CASCADE,
    source_release_id uuid NOT NULL,
    source_entry_id text NOT NULL,
    source_revision integer NOT NULL,
    field_release_id uuid NOT NULL,
    field_entry_id text NOT NULL,
    field_revision integer NOT NULL,
    name text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 100),
    duration_minutes integer CHECK (duration_minutes > 0),
    physical_total integer,
    ended_at timestamptz,
    FOREIGN KEY (source_release_id, source_entry_id, source_revision)
        REFERENCES grimoria.catalog_entries(release_id, entry_id, revision),
    FOREIGN KEY (field_release_id, field_entry_id, field_revision)
        REFERENCES grimoria.catalog_entries(release_id, entry_id, revision)
);

CREATE INDEX active_environment_suppression_zones
    ON grimoria.environment_suppression_zones(campaign_id, id) WHERE ended_at IS NULL;

CREATE VIEW grimoria.active_suppression_sources AS
    SELECT campaign_id, id FROM grimoria.character_concentrations WHERE ended_at IS NULL
    UNION ALL
    SELECT campaign_id, id FROM grimoria.environment_suppression_zones WHERE ended_at IS NULL;
