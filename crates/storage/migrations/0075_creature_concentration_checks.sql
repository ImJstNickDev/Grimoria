-- A physical response is bound to the creature instance and the controller's
-- enrollment at the time of the request. The encounter owns the active cast.
CREATE TABLE grimoria.creature_concentration_checks (
    roll_id uuid PRIMARY KEY,
    campaign_id uuid NOT NULL,
    encounter_id uuid NOT NULL REFERENCES grimoria.combat_encounters ON DELETE CASCADE,
    participant_id uuid NOT NULL,
    concentration_id uuid NOT NULL,
    trigger_command_id uuid NOT NULL,
    trigger text NOT NULL CHECK (trigger IN ('damage','environment')),
    resolution_mode text NOT NULL CHECK (resolution_mode IN ('automatic','assisted','manual')),
    controller_id uuid,
    account_id uuid,
    joined_at timestamptz,
    target_name text NOT NULL,
    modifier integer,
    status text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','answered','cancelled')),
    revision integer NOT NULL DEFAULT 1,
    total integer,
    outcome text CHECK (outcome IN ('retained','lost')),
    retired_at timestamptz,
    FOREIGN KEY (campaign_id,roll_id) REFERENCES grimoria.narrative_rolls(campaign_id,id) ON DELETE CASCADE,
    UNIQUE (encounter_id,participant_id,trigger_command_id),
    CHECK (num_nonnulls(controller_id,account_id,joined_at) IN (0,3))
);
CREATE INDEX active_creature_concentration_checks
    ON grimoria.creature_concentration_checks(encounter_id,participant_id,concentration_id)
    WHERE retired_at IS NULL;

CREATE TABLE grimoria.creature_concentration_targets (
    encounter_id uuid NOT NULL REFERENCES grimoria.combat_encounters ON DELETE CASCADE,
    concentration_id uuid NOT NULL,
    participant_id uuid NOT NULL,
    effect_id uuid NOT NULL UNIQUE,
    ended_at timestamptz,
    consequence jsonb,
    PRIMARY KEY (concentration_id,participant_id)
);
CREATE INDEX ended_creature_concentration_targets
    ON grimoria.creature_concentration_targets(participant_id) WHERE ended_at IS NOT NULL;

-- Sheet-side commands can terminate a creature's focus after its summoner loses
-- concentration or a suppression source ends. They never lock the encounter.
CREATE TABLE grimoria.creature_concentration_ends (
    campaign_id uuid NOT NULL REFERENCES grimoria.campaigns,
    concentration_id uuid NOT NULL,
    ended_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (campaign_id,concentration_id)
);

-- Concentration can outlast an encounter. Keep the same instance available
-- when a creature leaves the initiative list before the encounter closes.
CREATE TABLE grimoria.combat_creature_suspensions (
    encounter_id uuid NOT NULL REFERENCES grimoria.combat_encounters ON DELETE CASCADE,
    participant_id uuid NOT NULL,
    state jsonb NOT NULL,
    PRIMARY KEY (encounter_id,participant_id)
);
