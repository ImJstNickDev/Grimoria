ALTER TABLE grimoria.combat_bound_creature_calls
    ADD COLUMN binding_id uuid NOT NULL DEFAULT gen_random_uuid(),
    ADD COLUMN in_custody boolean NOT NULL DEFAULT true,
    ADD COLUMN previous_encounter_id uuid REFERENCES grimoria.combat_encounters ON DELETE SET NULL,
    ADD CONSTRAINT bound_creature_distinct_source CHECK (previous_encounter_id <> encounter_id);

-- Closed encounters from the earlier runtime remain selectable history. Their
-- records cannot establish an active relationship without a new attestation.
UPDATE grimoria.combat_bound_creature_calls b
   SET in_custody=false
  FROM grimoria.combat_encounters e
 WHERE e.id=b.encounter_id AND (e.ended_at IS NOT NULL OR NOT b.attached);

ALTER TABLE grimoria.combat_bound_creature_calls
    ADD CONSTRAINT bound_creature_active_service CHECK (NOT in_custody OR attached);
CREATE UNIQUE INDEX combat_bound_creature_item_custody
    ON grimoria.combat_bound_creature_calls(campaign_id,item_id)
    WHERE in_custody AND live_item_id IS NOT NULL;
CREATE UNIQUE INDEX combat_bound_creature_individual_custody
    ON grimoria.combat_bound_creature_calls(campaign_id,creature_id)
    WHERE in_custody AND live_item_id IS NOT NULL;
