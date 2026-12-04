CREATE TABLE grimoria.narrative_documents (
    id uuid PRIMARY KEY,
    campaign_id uuid NOT NULL REFERENCES grimoria.campaigns (id) ON DELETE CASCADE,
    author_id uuid NOT NULL,
    draft_revision uuid NOT NULL,
    content jsonb NOT NULL CHECK (jsonb_typeof(content) = 'object'),
    updated_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    UNIQUE (campaign_id, id),
    FOREIGN KEY (campaign_id, author_id) REFERENCES grimoria.memberships (campaign_id, account_id)
);

CREATE INDEX narrative_documents_page_idx
    ON grimoria.narrative_documents (campaign_id, updated_at DESC, id DESC);

CREATE TABLE grimoria.narrative_revisions (
    id uuid PRIMARY KEY,
    campaign_id uuid NOT NULL,
    document_id uuid NOT NULL,
    content jsonb NOT NULL CHECK (jsonb_typeof(content) = 'object'),
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    UNIQUE (campaign_id, id),
    FOREIGN KEY (campaign_id, document_id)
        REFERENCES grimoria.narrative_documents (campaign_id, id) ON DELETE CASCADE
);

CREATE INDEX narrative_revisions_page_idx
    ON grimoria.narrative_revisions (campaign_id, document_id, created_at DESC, id DESC);
CREATE INDEX narrative_revision_assets_idx
    ON grimoria.narrative_revisions USING gin ((content -> 'assetIds'));

CREATE TABLE grimoria.narrative_publications (
    id uuid PRIMARY KEY,
    campaign_id uuid NOT NULL,
    revision_id uuid NOT NULL,
    session_id uuid,
    author_id uuid NOT NULL,
    notice jsonb NOT NULL CHECK (jsonb_typeof(notice) = 'object'),
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    UNIQUE (campaign_id, id),
    FOREIGN KEY (campaign_id, revision_id)
        REFERENCES grimoria.narrative_revisions (campaign_id, id) ON DELETE CASCADE,
    FOREIGN KEY (campaign_id, session_id) REFERENCES grimoria.game_sessions (campaign_id, id),
    FOREIGN KEY (campaign_id, author_id) REFERENCES grimoria.memberships (campaign_id, account_id)
);

CREATE INDEX narrative_publications_page_idx
    ON grimoria.narrative_publications (campaign_id, created_at DESC, id DESC);
CREATE INDEX narrative_publications_revision_idx
    ON grimoria.narrative_publications (campaign_id, revision_id, created_at DESC, id DESC);

CREATE TABLE grimoria.narrative_targets (
    campaign_id uuid NOT NULL,
    publication_id uuid NOT NULL,
    account_id uuid NOT NULL,
    joined_at timestamptz NOT NULL,
    character_id uuid,
    notice jsonb NOT NULL CHECK (jsonb_typeof(notice) = 'object'),
    is_current boolean NOT NULL DEFAULT true,
    hidden_at timestamptz,
    revoked_at timestamptz,
    delivered_at timestamptz,
    read_at timestamptz,
    revealed_at timestamptz,
    pinned boolean NOT NULL DEFAULT false,
    PRIMARY KEY (publication_id, account_id),
    CHECK (NOT is_current OR (hidden_at IS NULL AND revoked_at IS NULL)),
    CHECK (read_at IS NULL OR delivered_at IS NOT NULL),
    FOREIGN KEY (campaign_id, publication_id)
        REFERENCES grimoria.narrative_publications (campaign_id, id) ON DELETE CASCADE,
    FOREIGN KEY (campaign_id, account_id) REFERENCES grimoria.memberships (campaign_id, account_id),
    FOREIGN KEY (campaign_id, character_id) REFERENCES grimoria.characters (campaign_id, id)
);

CREATE INDEX narrative_targets_player_idx
    ON grimoria.narrative_targets (campaign_id, account_id, joined_at, publication_id);
CREATE UNIQUE INDEX narrative_current_program_idx
    ON grimoria.narrative_targets (campaign_id, account_id) WHERE is_current;

CREATE TABLE grimoria.narrative_program_revisions (
    campaign_id uuid PRIMARY KEY REFERENCES grimoria.campaigns (id) ON DELETE CASCADE,
    revision bigint NOT NULL CHECK (revision >= 0)
);

-- The grant is scoped to the original enrollment and, for character knowledge,
-- to the current playable character. An account-level grant has no character.
CREATE VIEW grimoria.narrative_visible_targets AS
SELECT t.*
FROM grimoria.narrative_targets t
JOIN grimoria.memberships m
    ON (m.campaign_id, m.account_id, m.joined_at) = (t.campaign_id, t.account_id, t.joined_at)
    AND m.role = 'player' AND m.revoked_at IS NULL
JOIN grimoria.accounts a ON a.id = m.account_id AND NOT a.suspended
WHERE t.hidden_at IS NULL AND t.revoked_at IS NULL
  AND (t.character_id IS NULL OR EXISTS (
      SELECT 1 FROM grimoria.characters c
      WHERE (c.campaign_id, c.id, c.account_id) = (t.campaign_id, t.character_id, t.account_id)
          AND c.status = 'active'
  ));

CREATE VIEW grimoria.narrative_asset_grants AS
SELECT t.campaign_id, t.account_id, asset.id AS asset_id
FROM grimoria.narrative_visible_targets t
JOIN grimoria.narrative_publications p ON (p.campaign_id, p.id) = (t.campaign_id, t.publication_id)
JOIN grimoria.narrative_revisions r ON (r.campaign_id, r.id) = (p.campaign_id, p.revision_id)
JOIN grimoria.assets asset ON asset.campaign_id = t.campaign_id AND asset.audience = 'private'
    AND (r.content -> 'assetIds') ? asset.id::text;
