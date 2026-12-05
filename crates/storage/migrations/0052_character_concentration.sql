-- A cast has its own identity even when the same spell is cast twice.
CREATE TABLE grimoria.character_concentrations (
    campaign_id uuid NOT NULL,
    character_id uuid NOT NULL,
    id uuid NOT NULL,
    release_id uuid NOT NULL,
    entry_id text NOT NULL,
    source_revision integer NOT NULL,
    edition text NOT NULL CHECK (edition IN ('2014', '2024')),
    save_advantage boolean NOT NULL DEFAULT false,
    started_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    ended_at timestamptz,
    PRIMARY KEY (campaign_id, character_id, id),
    UNIQUE (campaign_id, id),
    FOREIGN KEY (campaign_id, character_id)
        REFERENCES grimoria.character_sheets(campaign_id, character_id) ON DELETE CASCADE,
    FOREIGN KEY (release_id, entry_id, source_revision)
        REFERENCES grimoria.catalog_entries(release_id, entry_id, revision)
);
CREATE UNIQUE INDEX one_active_concentration
    ON grimoria.character_concentrations(campaign_id, character_id)
    WHERE ended_at IS NULL;

CREATE TABLE grimoria.concentration_checks (
    campaign_id uuid NOT NULL,
    character_id uuid NOT NULL,
    concentration_id uuid NOT NULL,
    roll_id uuid NOT NULL,
    damage_command_id uuid NOT NULL,
    resolution_mode text NOT NULL CHECK (resolution_mode IN ('automatic', 'assisted', 'manual')),
    outcome text CHECK (outcome IN ('retained', 'lost')),
    PRIMARY KEY (roll_id, character_id),
    UNIQUE (campaign_id, character_id, damage_command_id),
    FOREIGN KEY (campaign_id, character_id, concentration_id)
        REFERENCES grimoria.character_concentrations ON DELETE CASCADE,
    FOREIGN KEY (roll_id, character_id)
        REFERENCES grimoria.narrative_roll_targets ON DELETE CASCADE
);
CREATE INDEX concentration_checks_by_cast
    ON grimoria.concentration_checks(campaign_id, character_id, concentration_id);
