-- The link keeps the original cast and target. A returning creature retains its
-- participant identity, and therefore the same concentration dependency.
CREATE TABLE grimoria.magic_cast_creature_effects (
    cast_id uuid NOT NULL REFERENCES grimoria.magic_casts(id) ON DELETE CASCADE,
    campaign_id uuid NOT NULL REFERENCES grimoria.campaigns,
    encounter_id uuid NOT NULL REFERENCES grimoria.combat_encounters ON DELETE CASCADE,
    participant_id uuid NOT NULL,
    effect_id uuid NOT NULL UNIQUE,
    concentration_id uuid,
    ended_at timestamptz,
    potential_consequence jsonb,
    consequence jsonb,
    settled boolean NOT NULL DEFAULT false,
    PRIMARY KEY (cast_id, encounter_id, participant_id),
    FOREIGN KEY (campaign_id,concentration_id) REFERENCES grimoria.character_concentrations(campaign_id,id)
);
CREATE INDEX cast_creature_effects_by_concentration
    ON grimoria.magic_cast_creature_effects(campaign_id,concentration_id) WHERE ended_at IS NULL;
CREATE INDEX cast_creature_effects_pending_transition
    ON grimoria.magic_cast_creature_effects(campaign_id,participant_id) WHERE ended_at IS NOT NULL AND NOT settled;
