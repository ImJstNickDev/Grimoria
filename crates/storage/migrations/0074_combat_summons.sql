CREATE TABLE grimoria.combat_summons (
    id uuid PRIMARY KEY,
    campaign_id uuid NOT NULL REFERENCES grimoria.campaigns,
    encounter_id uuid NOT NULL REFERENCES grimoria.combat_encounters ON DELETE CASCADE,
    creator_id uuid NOT NULL,
    item_id uuid,
    cast_id uuid UNIQUE REFERENCES grimoria.magic_casts ON DELETE CASCADE,
    concentration_id uuid,
    source_release_id uuid NOT NULL,
    source_entry_id text NOT NULL,
    source_revision integer NOT NULL,
    profile jsonb NOT NULL,
    placement jsonb NOT NULL,
    expires_cycle integer,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    ended_at timestamptz,
    end_reason text CHECK (end_reason IN ('dead', 'zeroHitPoints', 'expired', 'dismissed', 'concentration', 'encounterClosed')),
    control_lost boolean NOT NULL DEFAULT false,
    CHECK ((item_id IS NULL) <> (cast_id IS NULL)),
    CHECK ((ended_at IS NULL) = (end_reason IS NULL)),
    FOREIGN KEY (campaign_id, concentration_id)
        REFERENCES grimoria.character_concentrations(campaign_id, id),
    FOREIGN KEY (source_release_id, source_entry_id, source_revision)
        REFERENCES grimoria.catalog_entries(release_id, entry_id, revision)
);
CREATE INDEX combat_summons_encounter ON grimoria.combat_summons(encounter_id);
CREATE INDEX combat_summons_item ON grimoria.combat_summons(campaign_id, item_id)
    WHERE item_id IS NOT NULL AND ended_at IS NULL;
CREATE INDEX combat_summons_concentration ON grimoria.combat_summons(campaign_id, concentration_id)
    WHERE ended_at IS NULL AND concentration_id IS NOT NULL;
