ALTER TABLE grimoria.combat_summons
    ADD COLUMN transformed_item_id uuid,
    ADD FOREIGN KEY (campaign_id, transformed_item_id)
        REFERENCES grimoria.inventory_items(campaign_id, id),
    ADD CHECK (transformed_item_id IS NULL OR (cast_id IS NOT NULL AND item_id IS NULL));

ALTER TABLE grimoria.combat_summons
    DROP CONSTRAINT combat_summons_end_reason_check,
    ADD CONSTRAINT combat_summons_end_reason_check CHECK (end_reason IN
        ('dead', 'zeroHitPoints', 'expired', 'dismissed', 'concentration', 'encounterClosed', 'dispelled'));

CREATE UNIQUE INDEX combat_summons_active_transformed_item
    ON grimoria.combat_summons(campaign_id, transformed_item_id)
    WHERE transformed_item_id IS NOT NULL AND ended_at IS NULL;
