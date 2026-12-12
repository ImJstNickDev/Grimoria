CREATE TABLE grimoria.weapon_bonus_allocations (
    campaign_id uuid NOT NULL REFERENCES grimoria.campaigns ON DELETE CASCADE,
    encounter_id uuid NOT NULL,
    visit integer NOT NULL,
    participant_id uuid NOT NULL,
    character_id uuid NOT NULL,
    item_id uuid NOT NULL,
    source_release_id uuid NOT NULL,
    source jsonb NOT NULL CHECK (jsonb_typeof(source) = 'object'),
    total smallint NOT NULL CHECK (total BETWEEN 1 AND 3),
    armor smallint NOT NULL CHECK (armor BETWEEN 0 AND total),
    held_revision integer CHECK (held_revision > 0),
    ended_at timestamptz,
    PRIMARY KEY (encounter_id, visit, character_id, item_id),
    FOREIGN KEY (encounter_id, visit) REFERENCES grimoria.combat_visits ON DELETE CASCADE,
    FOREIGN KEY (campaign_id, character_id) REFERENCES grimoria.character_sheets(campaign_id, character_id) ON DELETE CASCADE,
    FOREIGN KEY (campaign_id, item_id) REFERENCES grimoria.inventory_items(campaign_id, id) ON DELETE CASCADE
);

CREATE UNIQUE INDEX weapon_bonus_allocations_active
    ON grimoria.weapon_bonus_allocations(campaign_id, encounter_id, character_id, item_id)
    WHERE ended_at IS NULL;
