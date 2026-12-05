ALTER TABLE grimoria.narrative_rolls
    DROP CONSTRAINT narrative_rolls_kind_check,
    ADD CONSTRAINT narrative_rolls_kind_check
        CHECK (kind IN ('ability','skill','save','initiative','custom','attack')),
    ADD COLUMN attack_context jsonb,
    ADD COLUMN attack_critical_on_hit boolean NOT NULL DEFAULT false,
    ADD CONSTRAINT narrative_roll_attack_context CHECK (
        (kind='attack') = (attack_context IS NOT NULL)
        AND (kind<>'attack' OR session_id IS NOT NULL)
        AND (kind='attack' OR NOT attack_critical_on_hit)
    );

ALTER TABLE grimoria.narrative_roll_targets
    ADD COLUMN attack_outcome text CHECK (attack_outcome IN ('miss','hit','critical')),
    ADD COLUMN attack_critical_cause text CHECK (attack_critical_cause IN ('condition','declared')),
    ADD CONSTRAINT narrative_roll_attack_critical_cause CHECK (
        (attack_outcome IS NOT DISTINCT FROM 'critical') = (attack_critical_cause IS NOT NULL)
    );
