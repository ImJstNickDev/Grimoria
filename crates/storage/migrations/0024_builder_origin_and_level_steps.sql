ALTER TABLE grimoria.builder_drafts
    DROP CONSTRAINT builder_drafts_wizard_step_check,
    ADD CONSTRAINT builder_drafts_wizard_step_check
    CHECK (wizard_step IS NULL OR (mode = 'guided' AND wizard_step IN (
        'species', 'lineage', 'level', 'class', 'subclass', 'background', 'abilities', 'features',
        'proficiencies', 'options', 'hp', 'spells', 'equipment', 'profile'
    )));
