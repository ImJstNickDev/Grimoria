CREATE TABLE grimoria.narrative_rolls (
    id uuid PRIMARY KEY,
    campaign_id uuid NOT NULL REFERENCES grimoria.campaigns,
    session_id uuid,
    author_id uuid NOT NULL REFERENCES grimoria.accounts,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    kind text NOT NULL CHECK (kind IN ('ability','skill','save','initiative','custom')),
    stat text,
    label text NOT NULL CHECK (char_length(label) BETWEEN 1 AND 160),
    instructions text NOT NULL CHECK (char_length(instructions)<=4000),
    mode text NOT NULL CHECK (mode IN ('normal','advantage','disadvantage')),
    dc int, public_dc boolean NOT NULL,
    adjustment int NOT NULL,
    deadline timestamptz,
    UNIQUE (campaign_id,id),
    FOREIGN KEY (campaign_id,session_id) REFERENCES grimoria.game_sessions(campaign_id,id)
);
CREATE INDEX narrative_rolls_page ON grimoria.narrative_rolls(campaign_id,created_at DESC,id DESC);
CREATE TABLE grimoria.narrative_roll_targets (
    campaign_id uuid NOT NULL,
    roll_id uuid NOT NULL,
    character_id uuid NOT NULL,
    account_id uuid NOT NULL,
    joined_at timestamptz NOT NULL,
    name text NOT NULL,
    sheet_revision int,
    modifier float8,
    revision int NOT NULL DEFAULT 1,
    status text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','answered','cancelled')),
    total int,
    PRIMARY KEY (roll_id,character_id),
    UNIQUE (roll_id,account_id),
    FOREIGN KEY (campaign_id,roll_id) REFERENCES grimoria.narrative_rolls(campaign_id,id),
    FOREIGN KEY (campaign_id,character_id) REFERENCES grimoria.characters(campaign_id,id),
    FOREIGN KEY (campaign_id,account_id) REFERENCES grimoria.memberships(campaign_id,account_id)
);
CREATE INDEX narrative_roll_targets_inbox ON grimoria.narrative_roll_targets(campaign_id,account_id,character_id,roll_id);
