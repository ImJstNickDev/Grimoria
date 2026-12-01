CREATE TABLE grimoria.characters (
    id uuid PRIMARY KEY,
    campaign_id uuid NOT NULL,
    account_id uuid NOT NULL,
    name text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 100),
    status text NOT NULL DEFAULT 'inactive' CHECK (status IN ('inactive', 'active', 'archived')),
    reveal_target_id uuid NOT NULL DEFAULT gen_random_uuid() UNIQUE,
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (campaign_id, id),
    FOREIGN KEY (campaign_id, account_id)
        REFERENCES grimoria.memberships (campaign_id, account_id)
);

CREATE UNIQUE INDEX characters_one_active
    ON grimoria.characters (campaign_id, account_id)
    WHERE status = 'active';

CREATE TABLE grimoria.public_identities (
    campaign_id uuid NOT NULL,
    account_id uuid NOT NULL,
    mode text NOT NULL CHECK (mode IN ('account', 'character', 'alias')),
    alias text CHECK (char_length(alias) BETWEEN 1 AND 100),
    CHECK (mode <> 'alias' OR alias IS NOT NULL),
    PRIMARY KEY (campaign_id, account_id),
    FOREIGN KEY (campaign_id, account_id)
        REFERENCES grimoria.memberships (campaign_id, account_id)
);

CREATE TABLE grimoria.character_disclosures (
    campaign_id uuid NOT NULL,
    subject_character_id uuid NOT NULL,
    field text NOT NULL CHECK (field = 'name'),
    audience_character_id uuid,
    created_by uuid NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE NULLS NOT DISTINCT (campaign_id, subject_character_id, field, audience_character_id),
    FOREIGN KEY (campaign_id, subject_character_id)
        REFERENCES grimoria.characters (campaign_id, id),
    FOREIGN KEY (campaign_id, audience_character_id)
        REFERENCES grimoria.characters (campaign_id, id),
    FOREIGN KEY (campaign_id, created_by)
        REFERENCES grimoria.memberships (campaign_id, account_id)
);

COMMENT ON COLUMN grimoria.character_disclosures.audience_character_id
    IS 'Null grants visibility to current authorized campaign members';
