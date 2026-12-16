CREATE TABLE grimoria.combat_item_attack_replacements (
    id uuid PRIMARY KEY,
    encounter_id uuid NOT NULL REFERENCES grimoria.combat_encounters ON DELETE CASCADE,
    source_participant_id uuid NOT NULL,
    source_character_id uuid NOT NULL,
    target_participant_id uuid NOT NULL,
    target_character_id uuid,
    visit integer NOT NULL CHECK (visit >= 0),
    attack_action_id uuid NOT NULL,
    attack_number integer NOT NULL CHECK (attack_number > 0),
    attested_attack_count integer NOT NULL CHECK (attested_attack_count >= attack_number),
    item_id uuid NOT NULL,
    item_revision integer NOT NULL CHECK (item_revision > 0),
    effect_id uuid NOT NULL,
    source_release_id uuid NOT NULL,
    item_reference jsonb NOT NULL CHECK (jsonb_typeof(item_reference)='object' AND item_reference ? 'entryId'),
    profile jsonb NOT NULL CHECK (jsonb_typeof(profile)='object'),
    save_dc integer NOT NULL CHECK (save_dc BETWEEN 1 AND 40),
    save_roll_id uuid REFERENCES grimoria.narrative_rolls ON DELETE SET NULL,
    resolution jsonb CHECK (jsonb_typeof(resolution)='object'),
    UNIQUE (encounter_id, visit, source_character_id, attack_action_id, attack_number),
    CHECK (target_participant_id <> source_participant_id)
);

CREATE UNIQUE INDEX combat_item_attack_replacements_source_visit
    ON grimoria.combat_item_attack_replacements(encounter_id,visit,source_character_id,(item_reference->>'entryId'));

CREATE UNIQUE INDEX combat_item_attack_replacements_save
    ON grimoria.combat_item_attack_replacements(save_roll_id) WHERE save_roll_id IS NOT NULL;
