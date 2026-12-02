ALTER TABLE grimoria.game_sessions ADD UNIQUE (campaign_id, id);

CREATE TABLE grimoria.game_command_receipts (
    campaign_id uuid NOT NULL,
    actor_id uuid NOT NULL,
    actor_joined_at timestamptz NOT NULL,
    command_id uuid NOT NULL,
    request_hash bytea NOT NULL CHECK (octet_length(request_hash) = 32),
    outcome jsonb,
    PRIMARY KEY (campaign_id, actor_id, command_id),
    FOREIGN KEY (campaign_id, actor_id) REFERENCES grimoria.memberships (campaign_id, account_id)
);

CREATE TABLE grimoria.game_events (
    id uuid PRIMARY KEY,
    campaign_id uuid NOT NULL REFERENCES grimoria.campaigns (id),
    session_id uuid,
    character_id uuid,
    actor_id uuid NOT NULL,
    kind text NOT NULL CHECK (btrim(kind) <> ''),
    schema_version smallint NOT NULL CHECK (schema_version > 0),
    occurred_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    command_id uuid,
    correlation_id uuid NOT NULL,
    before_state jsonb NOT NULL,
    after_state jsonb NOT NULL,
    disclosure_field text,
    disclosure_created_at timestamptz,
    disclosure_audience_character_id uuid,
    disclosure_audience_joined_at timestamptz,
    disclosure_value jsonb,
    CHECK (
        (disclosure_field IS NULL AND disclosure_created_at IS NULL
            AND disclosure_audience_character_id IS NULL AND disclosure_value IS NULL)
        OR (disclosure_field IS NOT NULL AND disclosure_created_at IS NOT NULL
            AND character_id IS NOT NULL AND disclosure_value IS NOT NULL)
    ),
    CHECK ((disclosure_audience_character_id IS NULL) = (disclosure_audience_joined_at IS NULL)),
    FOREIGN KEY (campaign_id, actor_id) REFERENCES grimoria.memberships (campaign_id, account_id),
    FOREIGN KEY (campaign_id, session_id) REFERENCES grimoria.game_sessions (campaign_id, id),
    FOREIGN KEY (campaign_id, character_id) REFERENCES grimoria.characters (campaign_id, id),
    FOREIGN KEY (campaign_id, disclosure_audience_character_id) REFERENCES grimoria.characters (campaign_id, id),
    FOREIGN KEY (campaign_id, actor_id, command_id)
        REFERENCES grimoria.game_command_receipts (campaign_id, actor_id, command_id)
);
CREATE INDEX game_events_campaign_idx
    ON grimoria.game_events (campaign_id, occurred_at DESC, id DESC);
CREATE INDEX game_events_character_idx
    ON grimoria.game_events (campaign_id, character_id, occurred_at DESC, id DESC);

-- The identity migration extends this view with explicit, revocable recipient
-- snapshots. History always uses the same visibility predicate as identity.
CREATE VIEW grimoria.visible_character_disclosure_grants AS
SELECT d.campaign_id, m.account_id, d.subject_character_id, d.field,
       d.audience_character_id, d.created_at
FROM grimoria.character_disclosures d
JOIN grimoria.characters source ON source.campaign_id = d.campaign_id
    AND source.id = d.subject_character_id AND source.status = 'active'
JOIN grimoria.memberships m ON m.campaign_id = d.campaign_id
    AND m.role = 'player' AND m.revoked_at IS NULL AND m.joined_at <= d.created_at
JOIN grimoria.accounts a ON a.id = m.account_id AND NOT a.suspended
JOIN grimoria.characters viewer ON viewer.campaign_id = d.campaign_id
    AND viewer.account_id = m.account_id AND viewer.status = 'active'
WHERE d.audience_character_id IS NULL OR d.audience_character_id = viewer.id;
