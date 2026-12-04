CREATE TABLE grimoria.character_rests (
    id uuid PRIMARY KEY,
    campaign_id uuid NOT NULL REFERENCES grimoria.campaigns (id),
    session_id uuid,
    kind text NOT NULL CHECK (kind IN ('short', 'long')),
    requirements_confirmed boolean NOT NULL,
    declared_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    declared_by uuid NOT NULL,
    command_id uuid NOT NULL,
    UNIQUE (campaign_id, id),
    FOREIGN KEY (campaign_id, session_id) REFERENCES grimoria.game_sessions (campaign_id, id),
    FOREIGN KEY (campaign_id, declared_by, command_id)
        REFERENCES grimoria.game_command_receipts (campaign_id, actor_id, command_id)
);

CREATE TABLE grimoria.character_rest_progress (
    campaign_id uuid NOT NULL,
    rest_id uuid NOT NULL,
    character_id uuid NOT NULL,
    owner_joined_at timestamptz NOT NULL,
    edition jsonb NOT NULL CHECK (jsonb_typeof(edition) = 'string'),
    override_reason text CHECK (char_length(btrim(override_reason)) BETWEEN 1 AND 500),
    pending_choices jsonb NOT NULL CHECK (jsonb_typeof(pending_choices) = 'array'),
    changes jsonb NOT NULL CHECK (jsonb_typeof(changes) = 'object'),
    PRIMARY KEY (rest_id, character_id),
    FOREIGN KEY (campaign_id, rest_id) REFERENCES grimoria.character_rests (campaign_id, id),
    FOREIGN KEY (campaign_id, character_id) REFERENCES grimoria.characters (campaign_id, id)
);

CREATE INDEX character_rest_progress_by_character
    ON grimoria.character_rest_progress (campaign_id, character_id, owner_joined_at);
