CREATE TABLE grimoria.builder_legacy_feat_printings (
    id uuid PRIMARY KEY,
    campaign_id uuid NOT NULL,
    account_id uuid NOT NULL,
    membership_joined_at timestamptz NOT NULL,
    draft_id uuid,
    character_id uuid,
    advancement_id uuid,
    actor_id uuid NOT NULL,
    reason text NOT NULL CHECK (char_length(btrim(reason)) BETWEEN 1 AND 1000),
    release_id uuid NOT NULL,
    entry_id text NOT NULL,
    entry_revision integer NOT NULL,
    revoked_at timestamptz,
    revoked_by uuid,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    CHECK ((draft_id IS NOT NULL AND character_id IS NULL AND advancement_id IS NULL)
        OR (draft_id IS NULL AND character_id IS NOT NULL AND advancement_id IS NOT NULL)),
    CHECK ((revoked_at IS NULL) = (revoked_by IS NULL)),
    FOREIGN KEY (campaign_id, draft_id, account_id)
        REFERENCES grimoria.builder_drafts(campaign_id, id, account_id) ON DELETE CASCADE,
    FOREIGN KEY (campaign_id, character_id, account_id)
        REFERENCES grimoria.character_sheets(campaign_id, character_id, account_id) ON DELETE CASCADE,
    FOREIGN KEY (campaign_id, actor_id) REFERENCES grimoria.memberships(campaign_id, account_id),
    FOREIGN KEY (campaign_id, revoked_by) REFERENCES grimoria.memberships(campaign_id, account_id),
    FOREIGN KEY (release_id, entry_id, entry_revision)
        REFERENCES grimoria.catalog_entries(release_id, entry_id, revision)
);

CREATE UNIQUE INDEX builder_legacy_draft_printing_active
    ON grimoria.builder_legacy_feat_printings(draft_id,membership_joined_at,release_id,entry_id,entry_revision)
    WHERE draft_id IS NOT NULL AND revoked_at IS NULL;
CREATE UNIQUE INDEX builder_legacy_advancement_printing_active
    ON grimoria.builder_legacy_feat_printings(character_id,advancement_id,membership_joined_at,release_id,entry_id,entry_revision)
    WHERE character_id IS NOT NULL AND revoked_at IS NULL;
