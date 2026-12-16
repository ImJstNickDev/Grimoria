ALTER TABLE grimoria.magic_casts
    ADD COLUMN summon_superseded_by uuid REFERENCES grimoria.magic_casts(id);

ALTER TABLE grimoria.combat_summons
    DROP CONSTRAINT combat_summons_end_reason_check,
    ADD CONSTRAINT combat_summons_end_reason_check CHECK (end_reason IN
        ('dead', 'zeroHitPoints', 'expired', 'dismissed', 'concentration', 'encounterClosed', 'dispelled', 'replaced'));
