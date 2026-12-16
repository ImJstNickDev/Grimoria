CREATE TABLE grimoria.builder_language_choice_permissions (
    id uuid PRIMARY KEY,
    campaign_id uuid NOT NULL,
    account_id uuid NOT NULL,
    draft_id uuid,
    membership_joined_at timestamptz NOT NULL,
    actor_id uuid NOT NULL,
    reason text NOT NULL CHECK (char_length(btrim(reason)) BETWEEN 1 AND 1000),
    choice_id text NOT NULL CHECK (char_length(choice_id) BETWEEN 1 AND 4096),
    option_id text NOT NULL CHECK (char_length(option_id) BETWEEN 1 AND 256),
    source_release_id uuid NOT NULL,
    source_entry_id text NOT NULL,
    source_revision integer NOT NULL,
    language_release_id uuid NOT NULL,
    language_entry_id text NOT NULL,
    language_revision integer NOT NULL,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    revoked_at timestamptz,
    revoked_by uuid,
    acquired_character_id uuid,
    CHECK ((revoked_at IS NULL) = (revoked_by IS NULL)),
    CHECK ((draft_id IS NULL) <> (acquired_character_id IS NULL)),
    CHECK (acquired_character_id IS NULL OR revoked_at IS NULL),
    FOREIGN KEY (campaign_id,draft_id,account_id)
        REFERENCES grimoria.builder_drafts(campaign_id,id,account_id) ON DELETE CASCADE,
    FOREIGN KEY (campaign_id,acquired_character_id,account_id)
        REFERENCES grimoria.character_sheets(campaign_id,character_id,account_id) ON DELETE CASCADE,
    FOREIGN KEY (campaign_id,actor_id) REFERENCES grimoria.memberships(campaign_id,account_id),
    FOREIGN KEY (campaign_id,revoked_by) REFERENCES grimoria.memberships(campaign_id,account_id),
    FOREIGN KEY (source_release_id,source_entry_id,source_revision)
        REFERENCES grimoria.catalog_entries(release_id,entry_id,revision),
    FOREIGN KEY (language_release_id,language_entry_id,language_revision)
        REFERENCES grimoria.catalog_entries(release_id,entry_id,revision)
);

CREATE UNIQUE INDEX builder_language_choice_permission_active
    ON grimoria.builder_language_choice_permissions
       (draft_id,membership_joined_at,source_release_id,language_release_id,choice_id,option_id)
    WHERE revoked_at IS NULL AND acquired_character_id IS NULL;

CREATE INDEX builder_language_choice_permission_acquired
    ON grimoria.builder_language_choice_permissions(acquired_character_id)
    WHERE acquired_character_id IS NOT NULL;
