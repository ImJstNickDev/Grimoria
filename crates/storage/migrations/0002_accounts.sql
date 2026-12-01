CREATE TABLE grimoria.accounts (
    id uuid PRIMARY KEY,
    username text NOT NULL UNIQUE,
    name text NOT NULL,
    role text NOT NULL CHECK (role IN ('owner', 'admin', 'member')),
    suspended boolean NOT NULL DEFAULT false,
    password_hash text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE grimoria.instance_setup (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    initialized boolean NOT NULL DEFAULT false,
    token_hash bytea CHECK (octet_length(token_hash) = 32),
    CHECK (NOT initialized OR token_hash IS NULL)
);

INSERT INTO grimoria.instance_setup DEFAULT VALUES;

CREATE TABLE grimoria.sessions (
    token_hash bytea PRIMARY KEY CHECK (octet_length(token_hash) = 32),
    account_id uuid NOT NULL REFERENCES grimoria.accounts(id) ON DELETE CASCADE,
    expires_at timestamptz NOT NULL
);

CREATE INDEX sessions_account_id ON grimoria.sessions (account_id);

CREATE TABLE grimoria.instance_invites (
    id uuid PRIMARY KEY,
    token_hash bytea NOT NULL UNIQUE CHECK (octet_length(token_hash) = 32),
    max_uses integer NOT NULL CHECK (max_uses > 0),
    remaining_uses integer NOT NULL CHECK (remaining_uses BETWEEN 0 AND max_uses),
    expires_at timestamptz NOT NULL,
    revoked boolean NOT NULL DEFAULT false,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE grimoria.login_attempts (
    bucket bytea PRIMARY KEY,
    attempts integer NOT NULL CHECK (attempts > 0),
    expires_at timestamptz NOT NULL
);
