CREATE TABLE grimoria.combat_bound_creature_calls (
    encounter_id uuid NOT NULL REFERENCES grimoria.combat_encounters ON DELETE CASCADE,
    campaign_id uuid NOT NULL REFERENCES grimoria.campaigns ON DELETE CASCADE,
    item_id uuid NOT NULL,
    live_item_id uuid CHECK (live_item_id = item_id),
    creature_id uuid NOT NULL,
    bearer_id uuid NOT NULL,
    pins jsonb NOT NULL CHECK (jsonb_typeof(pins) = 'object'),
    attached boolean NOT NULL DEFAULT true,
    absence jsonb CHECK (jsonb_typeof(absence) = 'object'),
    call_state jsonb CHECK (jsonb_typeof(call_state) = 'object'),
    PRIMARY KEY (encounter_id, item_id),
    UNIQUE (encounter_id, creature_id),
    FOREIGN KEY (campaign_id, live_item_id) REFERENCES grimoria.inventory_items(campaign_id, id)
        ON DELETE SET NULL (live_item_id)
);
