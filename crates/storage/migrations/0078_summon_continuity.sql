ALTER TABLE grimoria.combat_summons
    ADD COLUMN parked_at timestamptz,
    ADD COLUMN remaining_rounds integer,
    ADD COLUMN origin_participant_id uuid;

ALTER TABLE grimoria.combat_summons
    DROP CONSTRAINT combat_summons_check,
    ADD CONSTRAINT combat_summons_one_origin
        CHECK (num_nonnulls(item_id, cast_id, origin_participant_id) = 1),
    ADD CONSTRAINT combat_summons_parked_rounds
        CHECK (remaining_rounds IS NULL OR (parked_at IS NOT NULL AND remaining_rounds >= 0));

CREATE INDEX combat_summons_parked ON grimoria.combat_summons(campaign_id)
    WHERE parked_at IS NOT NULL AND ended_at IS NULL;
