-- A sheet is the rules and operational state of an existing Platform character.
-- The active status and unique player slot stay on grimoria.characters.
ALTER TABLE grimoria.characters ADD UNIQUE (campaign_id, id, account_id);

CREATE TABLE grimoria.character_sheets (
    character_id uuid PRIMARY KEY,
    campaign_id uuid NOT NULL,
    account_id uuid NOT NULL,
    mode text NOT NULL CHECK (mode IN ('guided', 'transcription')),
    revision integer NOT NULL DEFAULT 1 CHECK (revision > 0),
    build jsonb NOT NULL CHECK (jsonb_typeof(build) = 'object'),
    state jsonb NOT NULL CHECK (jsonb_typeof(state) = 'object'),
    evaluation jsonb CHECK (jsonb_typeof(evaluation) = 'object'),
    updated_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (campaign_id, character_id),
    UNIQUE (campaign_id, character_id, account_id),
    FOREIGN KEY (campaign_id, character_id, account_id)
        REFERENCES grimoria.characters(campaign_id, id, account_id) ON DELETE CASCADE
);

CREATE TABLE grimoria.builder_drafts (
    id uuid PRIMARY KEY,
    campaign_id uuid NOT NULL,
    account_id uuid NOT NULL,
    mode text NOT NULL CHECK (mode IN ('guided', 'transcription')),
    name text NOT NULL DEFAULT '' CHECK (char_length(name) <= 100),
    target_level smallint NOT NULL DEFAULT 1 CHECK (target_level BETWEEN 1 AND 20),
    revision integer NOT NULL DEFAULT 1 CHECK (revision > 0),
    build jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(build) = 'object'),
    policy jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(policy) = 'object'),
    transcription jsonb CHECK (transcription IS NULL OR (mode = 'transcription' AND jsonb_typeof(transcription) = 'object')),
    legacy_character_id uuid,
    character_id uuid UNIQUE,
    updated_at timestamptz NOT NULL DEFAULT now(),
    CHECK (legacy_character_id IS NULL OR character_id IS NULL OR legacy_character_id = character_id),
    UNIQUE (campaign_id, id, account_id),
    FOREIGN KEY (campaign_id, account_id)
        REFERENCES grimoria.memberships(campaign_id, account_id) ON DELETE CASCADE,
    FOREIGN KEY (campaign_id, legacy_character_id, account_id)
        REFERENCES grimoria.characters(campaign_id, id, account_id),
    FOREIGN KEY (campaign_id, character_id, account_id)
        REFERENCES grimoria.character_sheets(campaign_id, character_id, account_id)
);
CREATE INDEX builder_drafts_by_campaign ON grimoria.builder_drafts(campaign_id, updated_at DESC, id);

ALTER TABLE grimoria.catalog_references
    ADD COLUMN character_id uuid,
    ADD FOREIGN KEY (campaign_id, character_id, account_id)
        REFERENCES grimoria.character_sheets(campaign_id, character_id, account_id) ON DELETE CASCADE,
    ADD UNIQUE (character_id, release_id, entry_id, revision);

CREATE TABLE grimoria.character_sheet_history (
    character_id uuid NOT NULL,
    campaign_id uuid NOT NULL,
    revision integer NOT NULL CHECK (revision > 0),
    actor_id uuid NOT NULL,
    action text NOT NULL CHECK (btrim(action) <> ''),
    details jsonb NOT NULL CHECK (jsonb_typeof(details) = 'object'),
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (character_id, revision),
    FOREIGN KEY (campaign_id, character_id)
        REFERENCES grimoria.character_sheets(campaign_id, character_id) ON DELETE CASCADE,
    FOREIGN KEY (campaign_id, actor_id)
        REFERENCES grimoria.memberships(campaign_id, account_id)
);
