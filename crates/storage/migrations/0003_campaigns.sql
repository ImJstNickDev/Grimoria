CREATE TABLE grimoria.campaigns (
    id uuid PRIMARY KEY,
    name text NOT NULL CHECK (char_length(btrim(name)) BETWEEN 1 AND 100),
    owner_id uuid NOT NULL REFERENCES grimoria.accounts (id),
    created_at timestamptz NOT NULL DEFAULT clock_timestamp()
);

CREATE TABLE grimoria.memberships (
    campaign_id uuid NOT NULL REFERENCES grimoria.campaigns (id) ON DELETE CASCADE,
    account_id uuid NOT NULL REFERENCES grimoria.accounts (id),
    role text NOT NULL CHECK (role IN ('dm', 'player')),
    joined_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    revoked_at timestamptz,
    PRIMARY KEY (campaign_id, account_id)
);

CREATE INDEX active_campaigns_by_account
    ON grimoria.memberships (account_id, campaign_id) WHERE revoked_at IS NULL;

CREATE TABLE grimoria.campaign_invites (
    id uuid PRIMARY KEY,
    campaign_id uuid NOT NULL REFERENCES grimoria.campaigns (id) ON DELETE CASCADE,
    created_by uuid NOT NULL REFERENCES grimoria.accounts (id),
    token_hash bytea NOT NULL UNIQUE CHECK (octet_length(token_hash) = 32),
    role text NOT NULL CHECK (role IN ('dm', 'player')),
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    expires_at timestamptz NOT NULL,
    revoked_at timestamptz,
    max_uses integer NOT NULL CHECK (max_uses BETWEEN 1 AND 100),
    uses integer NOT NULL DEFAULT 0 CHECK (uses BETWEEN 0 AND max_uses)
);

CREATE INDEX campaign_invites_by_age
    ON grimoria.campaign_invites (campaign_id, created_at DESC, id);

CREATE TABLE grimoria.game_sessions (
    id uuid PRIMARY KEY,
    campaign_id uuid NOT NULL REFERENCES grimoria.campaigns (id) ON DELETE CASCADE,
    started_by uuid NOT NULL REFERENCES grimoria.accounts (id),
    started_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    ended_by uuid REFERENCES grimoria.accounts (id),
    ended_at timestamptz,
    CHECK ((ended_at IS NULL) = (ended_by IS NULL))
);

CREATE UNIQUE INDEX one_live_session_per_campaign
    ON grimoria.game_sessions (campaign_id) WHERE ended_at IS NULL;
