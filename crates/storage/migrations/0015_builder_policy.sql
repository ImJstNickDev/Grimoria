CREATE TABLE grimoria.builder_policies (
    campaign_id uuid NOT NULL REFERENCES grimoria.campaigns(id) ON DELETE CASCADE,
    mechanic text NOT NULL CHECK (mechanic = 'armor-class'),
    mode text NOT NULL CHECK (mode IN ('manual', 'assisted', 'automatic')),
    PRIMARY KEY (campaign_id, mechanic)
);

CREATE TABLE grimoria.builder_overrides (
    id uuid PRIMARY KEY,
    campaign_id uuid NOT NULL,
    draft_id uuid NOT NULL,
    account_id uuid NOT NULL,
    actor_id uuid NOT NULL,
    draft_revision integer NOT NULL CHECK (draft_revision > 1),
    reason text NOT NULL CHECK (char_length(btrim(reason)) BETWEEN 1 AND 1000),
    kind text NOT NULL CHECK (kind IN ('feat-prerequisite', 'armor-class')),
    feat_release_id uuid,
    feat_entry_id text,
    feat_revision integer,
    armor_class integer,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    UNIQUE (campaign_id, draft_id, draft_revision),
    FOREIGN KEY (campaign_id, draft_id, account_id)
        REFERENCES grimoria.builder_drafts(campaign_id, id, account_id),
    FOREIGN KEY (campaign_id, actor_id) REFERENCES grimoria.memberships(campaign_id, account_id),
    FOREIGN KEY (feat_release_id, feat_entry_id, feat_revision)
        REFERENCES grimoria.catalog_entries(release_id, entry_id, revision) MATCH FULL,
    CHECK ((kind = 'feat-prerequisite') = (feat_release_id IS NOT NULL)),
    CHECK ((kind = 'armor-class') = (armor_class IS NOT NULL))
);
