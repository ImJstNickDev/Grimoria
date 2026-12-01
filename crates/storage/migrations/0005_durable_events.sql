CREATE TABLE grimoria.audit_entries (
    id uuid PRIMARY KEY,
    actor_id uuid NOT NULL REFERENCES grimoria.accounts (id),
    campaign_id uuid REFERENCES grimoria.campaigns (id),
    action text NOT NULL,
    subject_id uuid NOT NULL,
    occurred_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE INDEX audit_entries_instance_idx
    ON grimoria.audit_entries (occurred_at DESC, id DESC) WHERE campaign_id IS NULL;
CREATE INDEX audit_entries_campaign_idx
    ON grimoria.audit_entries (campaign_id, occurred_at DESC, id DESC) WHERE campaign_id IS NOT NULL;

CREATE TABLE grimoria.outbox_clocks (
    campaign_id uuid PRIMARY KEY REFERENCES grimoria.campaigns (id),
    sequence bigint NOT NULL CHECK (sequence > 0)
);

CREATE TABLE grimoria.outbox_events (
    cursor uuid PRIMARY KEY,
    campaign_id uuid NOT NULL REFERENCES grimoria.campaigns (id),
    sequence bigint NOT NULL CHECK (sequence > 0),
    recipient_id uuid,
    kind text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    UNIQUE (campaign_id, sequence),
    FOREIGN KEY (campaign_id, recipient_id) REFERENCES grimoria.memberships (campaign_id, account_id)
);
CREATE INDEX outbox_events_public_idx
    ON grimoria.outbox_events (campaign_id, sequence) WHERE recipient_id IS NULL;
CREATE INDEX outbox_events_recipient_idx
    ON grimoria.outbox_events (campaign_id, recipient_id, sequence) WHERE recipient_id IS NOT NULL;

CREATE TABLE grimoria.notification_revisions (
    campaign_id uuid NOT NULL,
    session_id uuid NOT NULL REFERENCES grimoria.game_sessions (id),
    recipient_id uuid NOT NULL,
    recipient_joined_at timestamptz NOT NULL,
    revision uuid,
    PRIMARY KEY (campaign_id, session_id, recipient_id, recipient_joined_at),
    FOREIGN KEY (campaign_id, recipient_id) REFERENCES grimoria.memberships (campaign_id, account_id)
);

CREATE TABLE grimoria.notifications (
    id uuid PRIMARY KEY,
    campaign_id uuid NOT NULL,
    session_id uuid NOT NULL,
    recipient_id uuid NOT NULL,
    recipient_joined_at timestamptz NOT NULL,
    sender_id uuid NOT NULL REFERENCES grimoria.accounts (id),
    sender_name text NOT NULL,
    message text NOT NULL CHECK (char_length(message) BETWEEN 1 AND 2000),
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    dismissed_at timestamptz,
    FOREIGN KEY (campaign_id, session_id, recipient_id, recipient_joined_at)
        REFERENCES grimoria.notification_revisions
            (campaign_id, session_id, recipient_id, recipient_joined_at)
);
CREATE INDEX notifications_inbox_idx
    ON grimoria.notifications (campaign_id, session_id, recipient_id, recipient_joined_at, created_at, id)
    WHERE dismissed_at IS NULL;

CREATE TABLE grimoria.command_receipts (
    campaign_id uuid NOT NULL REFERENCES grimoria.campaigns (id),
    session_id uuid NOT NULL REFERENCES grimoria.game_sessions (id),
    actor_id uuid NOT NULL,
    command_id uuid NOT NULL,
    actor_joined_at timestamptz NOT NULL,
    recipient_id uuid NOT NULL,
    recipient_joined_at timestamptz NOT NULL,
    request_hash bytea NOT NULL CHECK (octet_length(request_hash) = 32),
    outcome jsonb,
    PRIMARY KEY (campaign_id, session_id, actor_id, command_id),
    FOREIGN KEY (campaign_id, actor_id) REFERENCES grimoria.memberships (campaign_id, account_id),
    FOREIGN KEY (campaign_id, recipient_id) REFERENCES grimoria.memberships (campaign_id, account_id)
);
