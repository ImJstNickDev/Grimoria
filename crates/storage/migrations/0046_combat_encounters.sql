CREATE TABLE grimoria.combat_definitions (
    id uuid PRIMARY KEY,
    campaign_id uuid NOT NULL REFERENCES grimoria.campaigns ON DELETE CASCADE,
    revision integer NOT NULL CHECK (revision > 0),
    UNIQUE (campaign_id,id)
);
CREATE TABLE grimoria.combat_definition_revisions (
    definition_id uuid NOT NULL REFERENCES grimoria.combat_definitions ON DELETE CASCADE,
    revision integer NOT NULL CHECK (revision > 0),
    body jsonb NOT NULL,
    PRIMARY KEY (definition_id,revision)
);
CREATE TABLE grimoria.combat_encounters (
    id uuid PRIMARY KEY,
    campaign_id uuid NOT NULL,
    session_id uuid NOT NULL,
    definition_id uuid,
    definition_revision integer,
    revision integer NOT NULL DEFAULT 1,
    state jsonb NOT NULL,
    roll_id uuid,
    ended_at timestamptz,
    FOREIGN KEY (campaign_id,session_id) REFERENCES grimoria.game_sessions(campaign_id,id),
    FOREIGN KEY (campaign_id,definition_id) REFERENCES grimoria.combat_definitions(campaign_id,id),
    FOREIGN KEY (definition_id,definition_revision) REFERENCES grimoria.combat_definition_revisions MATCH FULL,
    FOREIGN KEY (campaign_id,roll_id) REFERENCES grimoria.narrative_rolls(campaign_id,id)
);
CREATE UNIQUE INDEX combat_active ON grimoria.combat_encounters(campaign_id) WHERE ended_at IS NULL;
CREATE UNIQUE INDEX combat_roll ON grimoria.combat_encounters(roll_id) WHERE roll_id IS NOT NULL;
-- One activation per row visit. Cursor corrections traverse existing visits.
CREATE TABLE grimoria.combat_visits (
    encounter_id uuid NOT NULL REFERENCES grimoria.combat_encounters ON DELETE CASCADE,
    visit integer NOT NULL,
    row_id uuid NOT NULL,
    cycle integer NOT NULL,
    round integer NOT NULL,
    PRIMARY KEY(encounter_id,visit)
);
-- Group edits must not reset a member twice within a single initiative cycle.
CREATE TABLE grimoria.combat_boundaries (
    encounter_id uuid NOT NULL REFERENCES grimoria.combat_encounters ON DELETE CASCADE,
    cycle integer NOT NULL,
    member_id uuid NOT NULL,
    boundary text NOT NULL CHECK (boundary IN ('start','end')),
    PRIMARY KEY(encounter_id,cycle,member_id,boundary)
);
CREATE INDEX combat_history ON grimoria.game_events(campaign_id,(after_state->>'encounterId'),occurred_at DESC,id DESC) WHERE kind LIKE 'combat.%';
